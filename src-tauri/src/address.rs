use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::Client;
use tokio::net::UdpSocket;

use crate::coordinator;
use crate::error::{Error, Result};
use crate::profile::Profile;
use crate::tunnel::to_dual_stack;

const STUN_WAIT: Duration = Duration::from_secs(2);
const PROBE: Ipv6Addr = Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888);

pub async fn detect(client: &Client, profile: &Profile) -> Result<String> {
    if let Ok(address) = coordinator::my_address(client, profile).await {
        return Ok(address);
    }
    global_ipv6()
        .await
        .map(|address| address.to_string())
        .ok_or_else(|| {
            Error::invalid("could not detect your public address, enter it in the settings")
        })
}

pub async fn mapped_for_port(profile: &Profile, port: u16) -> Option<SocketAddr> {
    let server = coordinator::stun_server(profile).await?;
    let dual = onetun::stun::query(
        SocketAddr::new(Ipv6Addr::UNSPECIFIED.into(), port),
        to_dual_stack(server),
        STUN_WAIT,
    );
    match dual.await {
        Some(address) => Some(address),
        None if server.is_ipv4() => {
            let bind = SocketAddr::new(std::net::Ipv4Addr::UNSPECIFIED.into(), port);
            onetun::stun::query(bind, server, STUN_WAIT).await
        }
        None => None,
    }
}

async fn global_ipv6() -> Option<Ipv6Addr> {
    let socket = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).await.ok()?;
    socket.connect((PROBE, 9)).await.ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V6(address) if address.segments()[0] & 0xe000 == 0x2000 => Some(address),
        _ => None,
    }
}
