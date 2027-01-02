// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The client UDP port of eD2K and Kad, shared with a guest: another protocol that knows its own datagrams by a key.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use tokio::net::UdpSocket;

use crate::net::udp_route::{self, UdpRoute};
use crate::protocol::packet::protocol;

// What a plain datagram of eD2K or Kad starts with, which no datagram of a guest does.
const PLAIN: [u8; 7] = [
    protocol::EDONKEY,
    protocol::KAD,
    protocol::KAD_PACKED,
    protocol::EMULE,
    protocol::PACKED,
    protocol::UDP_RESERVED_1,
    protocol::UDP_RESERVED_2,
];

/// The other protocol on the port.
pub trait Guest: Send + Sync {
    /// Takes a datagram if it is one of its own.
    fn take(&self, from: SocketAddr, datagram: &[u8]) -> bool;

    /// eD2K or Kad send to a host, which may answer from now on without coming unasked.
    fn sending(&self, to: IpAddr);
}

/// What the owner of the port and its guest share besides the socket.
#[derive(Default)]
pub struct Sharing {
    route: Mutex<UdpRoute>,
    guest: Mutex<Option<Arc<dyn Guest>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sharing {
    pub fn route(&self) -> UdpRoute {
        lock(&self.route).clone()
    }

    pub fn set_route(&self, route: UdpRoute) {
        *lock(&self.route) = route;
    }

    fn guest(&self) -> Option<Arc<dyn Guest>> {
        lock(&self.guest).clone()
    }

    /// Whether the guest took a datagram of the port.
    pub fn is_for_guest(&self, from: SocketAddr, datagram: &[u8]) -> bool {
        datagram.first().is_some_and(|first| !PLAIN.contains(first))
            && self.guest().is_some_and(|guest| guest.take(from, datagram))
    }

    /// Sends a datagram of the owner.
    pub fn transmit(&self, socket: &Arc<UdpSocket>, to: SocketAddr, datagram: &[u8]) -> io::Result<()> {
        if let Some(guest) = self.guest() {
            guest.sending(to.ip());
        }
        udp_route::transmit(socket, &self.route(), to, datagram)
    }
}

/// The port as its guest uses it, until its owner closes it.
#[derive(Clone)]
pub struct GuestPort {
    socket: Weak<UdpSocket>,
    sharing: Arc<Sharing>,
    address: SocketAddr,
}

impl GuestPort {
    pub fn new(socket: &Arc<UdpSocket>, sharing: &Arc<Sharing>) -> io::Result<Self> {
        Ok(Self { socket: Arc::downgrade(socket), sharing: sharing.clone(), address: socket.local_addr()? })
    }

    /// Where the owner listens; an IPv6 address takes IPv4 too.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Whether the datagrams go straight to the network, over IPv6 too.
    pub fn is_direct(&self) -> bool {
        matches!(self.sharing.route(), UdpRoute::Direct)
    }

    /// Hands the datagrams of `guest` to it from now on, in place of another one.
    pub fn let_in(&self, guest: Arc<dyn Guest>) {
        *lock(&self.sharing.guest) = Some(guest);
    }

    pub fn leave(&self) {
        *lock(&self.sharing.guest) = None;
    }

    /// Sends a datagram along the route of the port, once there is room for it.
    pub async fn send(&self, to: SocketAddr, datagram: &[u8]) -> io::Result<()> {
        let socket = self.socket.upgrade().ok_or(io::ErrorKind::NotConnected)?;
        if let Some((target, data)) = udp_route::leaving(&socket, &self.sharing.route(), to, datagram)? {
            socket.send_to(&data, target).await?;
        }
        Ok(())
    }
}
