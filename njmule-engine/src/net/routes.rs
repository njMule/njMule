// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where outgoing connections go: from the network interface chosen, and through the proxy of the preferences. Both
//! are read at each connection, so new settings apply at once. The network passes its routes to every
//! outgoing connection.

use std::fmt;
use std::io;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::config::bind_interface::Binding;
use crate::config::proxy_settings::ProxySettings;
use crate::net::socks5::{self, Socks5Error};

// How long a proxy may take to tell its version.
const ASKING: Duration = Duration::from_secs(10);

type Read<T> = Arc<dyn Fn() -> T + Send + Sync>;

#[derive(Clone)]
pub struct Routes {
    proxy: Read<ProxySettings>,
    binding: Read<Binding>,
    // The address of the SOCKS proxy last asked, and whether it speaks version 4 alone.
    asked: Arc<Mutex<Option<(String, u16, bool)>>>,
}

impl Routes {
    /// Straight to the network from any interface.
    pub fn direct() -> Self {
        Self::new(ProxySettings::default, || Binding::Any)
    }

    pub fn new(
        proxy: impl Fn() -> ProxySettings + Send + Sync + 'static,
        binding: impl Fn() -> Binding + Send + Sync + 'static,
    ) -> Self {
        Self { proxy: Arc::new(proxy), binding: Arc::new(binding), asked: Arc::default() }
    }

    /// The proxy of the preferences now.
    pub fn proxy(&self) -> ProxySettings {
        (self.proxy)()
    }

    /// The interface outgoing connections leave from now.
    pub fn binding(&self) -> Binding {
        (self.binding)()
    }

    /// The local address to bind a socket to for the interface chosen now: none for any; an error while it is gone.
    pub fn local_address(&self) -> io::Result<Option<Ipv4Addr>> {
        match self.binding() {
            Binding::Any => Ok(None),
            Binding::Bound(address) => Ok(Some(address)),
            Binding::Missing(choice) => Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                format!("the network interface {choice} is not available"),
            )),
        }
    }

    /// Whether the SOCKS proxy chosen now speaks version 4 alone; asked once for each proxy.
    pub async fn is_socks4(&self) -> bool {
        let proxy = self.proxy();
        let known = self.asked.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((_, _, old)) = known.filter(|(host, port, _)| (host, *port) == (&proxy.host, proxy.port)) {
            return old;
        }
        let Ok(local) = self.local_address() else {
            return false;
        };
        let old = match socks5::open(&proxy, local, ASKING).await {
            Ok(_) => false,
            Err(Socks5Error::NotVersion5) => true,
            // Likely, not known: asked again the next time.
            Err(Socks5Error::Unanswered) => return true,
            // It may answer the next time.
            Err(_) => return false,
        };
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = Some((proxy.host, proxy.port, old));
        old
    }

    /// Whether our IPv6 address may be told to peers: not while njMule keeps to an interface of its own, such as a
    /// VPN's, nor through a proxy, as peers reaching us straight at our address would bypass what hides it.
    pub fn may_tell_public_ipv6(&self) -> bool {
        self.binding() == Binding::Any && !self.proxy().is_enabled()
    }
}

impl fmt::Debug for Routes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Routes").field("proxy", &self.proxy()).field("binding", &self.binding()).finish()
    }
}
