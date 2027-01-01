// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the datagrams of a UDP socket go: straight to the network, through the relay of a SOCKS5 proxy, or nowhere
//! while that relay is being reached, so that none leaves outside the proxy.

use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use tokio::net::UdpSocket;

use crate::net::socks5_udp::{self, Socks5Udp};
use crate::net::traffic;

#[derive(Debug, Clone, Default)]
pub enum UdpRoute {
    /// Straight to the network, and from it.
    #[default]
    Direct,
    /// Nothing goes or comes.
    Held,
    /// Through the relay of an association; nothing goes once it has ended.
    Through(Arc<Socks5Udp>),
}

impl UdpRoute {
    pub fn is_relayed(&self) -> bool {
        matches!(self, Self::Through(_))
    }

    /// Where the datagram that carries `data` to `to` (an IPv4 address) goes, and what it holds, if one may go now.
    pub fn outgoing(&self, to: SocketAddr, data: &[u8]) -> Option<(SocketAddr, Vec<u8>)> {
        match self {
            Self::Direct => Some((to, data.to_vec())),
            Self::Held => None,
            Self::Through(relay) => match to {
                SocketAddr::V4(v4) if relay.is_open() => Some((relay.relay(), socks5_udp::wrap(v4, data))),
                _ => None,
            },
        }
    }

    /// The sender and payload of `datagram`, just received from `from`; none for one to drop, such as one that reached
    /// the socket outside the relay, whose answer would leave outside the proxy.
    pub fn incoming<'d>(&self, from: SocketAddr, datagram: &'d [u8]) -> Option<(SocketAddr, &'d [u8])> {
        match self {
            Self::Direct => Some((from, datagram)),
            Self::Held => None,
            Self::Through(relay) => (from == relay.relay()).then(|| socks5_udp::unwrap(datagram)).flatten(),
        }
    }
}

impl fmt::Display for UdpRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direct => f.write_str("direct"),
            Self::Held => f.write_str("held"),
            Self::Through(relay) => write!(f, "through {}", relay.relay()),
        }
    }
}

/// What leaves `socket` for a `datagram` to `to` along `route`, and where to, unless the route holds it. A socket bound
/// to IPv6 and IPv4 at once reaches an IPv4 address as its mapped IPv6 one.
pub fn leaving(
    socket: &UdpSocket,
    route: &UdpRoute,
    to: SocketAddr,
    datagram: &[u8],
) -> io::Result<Option<(SocketAddr, Vec<u8>)>> {
    let Some((target, data)) = route.outgoing(to, datagram) else {
        return Ok(None);
    };
    let target = match (target, socket.local_addr()?) {
        (SocketAddr::V4(v4), SocketAddr::V6(_)) => SocketAddr::new(IpAddr::V6(v4.ip().to_ipv6_mapped()), v4.port()),
        _ => target,
    };
    Ok(Some((target, data)))
}

/// Sends `datagram` to `to` on `socket` along `route`, unless the route holds it.
pub fn transmit(socket: &Arc<UdpSocket>, route: &UdpRoute, to: SocketAddr, datagram: &[u8]) -> io::Result<()> {
    let Some((target, data)) = leaving(socket, route, to, datagram)? else {
        return Ok(());
    };
    match socket.try_send_to(&data, target) {
        Ok(_) => {}
        // Not known writable yet, as a socket just opened, or its buffer full: sent once it is.
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
            let socket = Arc::clone(socket);
            tokio::spawn(async move {
                if let Err(e) = socket.send_to(&data, target).await {
                    tracing::debug!("Cannot send a datagram to {target}: {e}");
                }
            });
        }
        Err(e) => return Err(e),
    }
    traffic::sent(datagram.len(), false);
    Ok(())
}
