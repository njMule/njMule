// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! TLS 1.3 of the `quic-obfs` binding (`Protocol.md` §4.1): mutual authentication with raw Ed25519 public keys
//! (RFC 7250), key exchange X25519 only, no SNI, no resumption.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Connection, ServerConfig, TransportConfig, VarInt};
use rand::RngExt;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{AlwaysResolvesClientRawPublicKeys, Resumption};
use rustls::crypto::ring::{kx_group, sign};
use rustls::crypto::{CryptoProvider, verify_tls13_signature_with_raw_key};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, SubjectPublicKeyInfoDer, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage};
use rustls::sign::CertifiedKey;
use rustls::{CertificateError, DigitallySignedStruct, DistinguishedName, PeerIncompatible, SignatureScheme};

use crate::ed3k::identity::{NodeId, NodeKey, validate_public_key_strict};
use crate::ed3k::transport::{ALPN, IDLE_TIMEOUT, MAX_BIDI_STREAMS, PING_INTERVAL};

/// The server name quinn asks for; never sent, as the binding has no SNI.
pub(crate) const SERVER_NAME: &str = "ed3k";

// SubjectPublicKeyInfo of an Ed25519 key up to the 32 key bytes (RFC 8410 §4).
const SPKI_PREFIX: [u8; 12] = [0x30, 0x2A, 0x30, 0x05, 0x06, 0x03, 0x2B, 0x65, 0x70, 0x03, 0x21, 0x00];
// QUIC packets of 1,200 bytes, never probed larger: with the obfuscation a full one is 1,213 bytes, which fits the
// IPv6 minimum MTU, and a side that sends no larger one needs no path check (§4.4).
const QUIC_MTU: u16 = 1_200;
// A file stream carries 256 KiB blocks: a few of them may be on their way.
const STREAM_WINDOW: u32 = 2 * 1024 * 1024;
const CONNECTION_WINDOW: u32 = 8 * 1024 * 1024;

/// Whom a dial expects to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Expected {
    Node(NodeId),
    /// The first 12 bytes of the node ID, as a derived eD2K user hash tells them (§14.2).
    Prefix([u8; 12]),
}

impl Expected {
    pub fn matches(&self, id: &NodeId) -> bool {
        match self {
            Self::Node(expected) => expected == id,
            Self::Prefix(prefix) => id.obf_id() == *prefix,
        }
    }

    pub fn obf_id(&self) -> [u8; 12] {
        match self {
            Self::Node(id) => id.obf_id(),
            Self::Prefix(prefix) => *prefix,
        }
    }
}

const INDEX_IDLE: Duration = Duration::from_secs(300);
const INDEX_PING: Duration = Duration::from_secs(240);
const INDEX_PING_OFTEN: Duration = Duration::from_secs(60);

/// Makes the TLS and QUIC configuration of both sides from our node key.
pub(crate) struct Tls {
    provider: Arc<CryptoProvider>,
    ours: Arc<CertifiedKey>,
    transport: Arc<TransportConfig>,
}

/// How long a connection we open may be silent (§4.1, §11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keeping {
    Usual,
    /// With an index node: longer, as it has many; `pinged` more often, for a router in front of us to keep it open.
    Index {
        pinged: bool,
    },
}

impl Tls {
    pub(crate) fn new(key: &NodeKey) -> io::Result<Self> {
        let mut provider = rustls::crypto::ring::default_provider();
        provider.kx_groups = vec![kx_group::X25519];
        let pkcs8 = key.pkcs8();
        let signing = sign::any_eddsa_type(&PrivatePkcs8KeyDer::from(pkcs8.as_slice())).map_err(io::Error::other)?;
        let ours = CertifiedKey::new(vec![CertificateDer::from(spki(&key.public_key_bytes()))], signing);
        Ok(Self { provider: Arc::new(provider), ours: Arc::new(ours), transport: Arc::new(transport(Keeping::Usual)?) })
    }

    pub(crate) fn server(&self) -> io::Result<ServerConfig> {
        let verifier = Arc::new(RawKeys { provider: self.provider.clone(), expected: None });
        let mut tls = rustls::ServerConfig::builder_with_provider(self.provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .with_client_cert_verifier(verifier)
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(self.ours.clone())));
        tls.alpn_protocols = vec![ALPN.to_vec()];
        tls.session_storage = Arc::new(NoServerSessionStorage {});
        tls.send_tls13_tickets = 0;
        let crypto = QuicServerConfig::try_from(tls).map_err(io::Error::other)?;
        let mut server = ServerConfig::with_crypto(Arc::new(crypto));
        server.transport_config(self.transport.clone());
        Ok(server)
    }

    pub(crate) fn client(&self, expected: Expected, keeping: Keeping) -> io::Result<ClientConfig> {
        let verifier = Arc::new(RawKeys { provider: self.provider.clone(), expected: Some(expected) });
        let mut tls = rustls::ClientConfig::builder_with_provider(self.provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_cert_resolver(Arc::new(AlwaysResolvesClientRawPublicKeys::new(self.ours.clone())));
        tls.alpn_protocols = vec![ALPN.to_vec()];
        tls.enable_sni = false;
        tls.resumption = Resumption::disabled();
        let crypto = QuicClientConfig::try_from(tls).map_err(io::Error::other)?;
        let mut client = ClientConfig::new(Arc::new(crypto));
        client.transport_config(match keeping {
            Keeping::Usual => self.transport.clone(),
            Keeping::Index { .. } => Arc::new(transport(keeping)?),
        });
        Ok(client)
    }
}

/// The public key the other side proved to hold.
pub(crate) fn peer_key(connection: &Connection) -> Option<[u8; 32]> {
    let shown = connection.peer_identity()?.downcast::<Vec<CertificateDer<'static>>>().ok()?;
    raw_key(shown.first()?)
}

fn spki(key: &[u8; 32]) -> Vec<u8> {
    let mut out = SPKI_PREFIX.to_vec();
    out.extend_from_slice(key);
    out
}

fn raw_key(spki: &[u8]) -> Option<[u8; 32]> {
    let key: [u8; 32] = spki.strip_prefix(SPKI_PREFIX.as_slice())?.try_into().ok()?;
    validate_public_key_strict(&key).ok()?;
    Some(key)
}

fn transport(keeping: Keeping) -> io::Result<TransportConfig> {
    let (idle, ping) = match keeping {
        Keeping::Usual => (IDLE_TIMEOUT, PING_INTERVAL),
        Keeping::Index { pinged } => {
            // Varied, for the clients of an index node not to ping at once.
            let share = rand::rng().random_range(0.9..1.1);
            (INDEX_IDLE, if pinged { INDEX_PING_OFTEN } else { INDEX_PING }.mul_f64(share))
        }
    };
    let mut transport = TransportConfig::default();
    transport
        .max_idle_timeout(Some(idle.try_into().map_err(io::Error::other)?))
        // Connections nobody uses are closed by their owner after the idle time (see `node`).
        .keep_alive_interval(Some(ping))
        .max_concurrent_bidi_streams(VarInt::from_u32(MAX_BIDI_STREAMS))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .datagram_receive_buffer_size(None)
        .initial_rtt(Duration::from_millis(200))
        .initial_mtu(QUIC_MTU)
        .min_mtu(QUIC_MTU)
        .mtu_discovery_config(None)
        .stream_receive_window(VarInt::from_u32(STREAM_WINDOW))
        .receive_window(VarInt::from_u32(CONNECTION_WINDOW))
        .enable_segmentation_offload(false);
    Ok(transport)
}

// Takes any valid Ed25519 key of a client, and of a server the one whose node ID was dialled: a dial to another node
// ends inside TLS, before our own key is shown.
struct RawKeys {
    provider: Arc<CryptoProvider>,
    expected: Option<Expected>,
}

impl fmt::Debug for RawKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawKeys").field("expected", &self.expected).finish_non_exhaustive()
    }
}

impl RawKeys {
    fn check(&self, shown: &CertificateDer<'_>) -> Result<(), rustls::Error> {
        let key = raw_key(shown).ok_or(rustls::Error::InvalidCertificate(CertificateError::BadEncoding))?;
        if self.expected.is_some_and(|expected| !expected.matches(&NodeId::from_public_key(&key))) {
            return Err(rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure));
        }
        Ok(())
    }

    fn signature(
        &self,
        message: &[u8],
        shown: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let key = SubjectPublicKeyInfoDer::from(shown.as_ref());
        verify_tls13_signature_with_raw_key(message, &key, dss, &self.provider.signature_verification_algorithms)
    }
}

fn no_tls12() -> rustls::Error {
    rustls::Error::PeerIncompatible(PeerIncompatible::Tls13RequiredForQuic)
}

impl ServerCertVerifier for RawKeys {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.check(end_entity).map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(no_tls12())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

impl ClientCertVerifier for RawKeys {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.check(end_entity).map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(no_tls12())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}
