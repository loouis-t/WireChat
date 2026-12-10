use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use onetun::TunnelHandle;
use onetun::config::{Config, PortForwardConfig, PortProtocol, PublicKey, StaticSecret};
use onetun::events::Bus;
use tokio::net::{TcpListener, lookup_host};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

use crate::courier::Courier;
use crate::db::{Message, Peer};
use crate::error::{Error, Result};
use crate::inbox::Inbox;
use crate::profile::decode_key;

const PEER_PORT: u16 = 49369;
const KEEPALIVE_SECONDS: u16 = 21;
const MTU: usize = 1280;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Tunnel {
    outbox: mpsc::UnboundedSender<Message>,
    wireguard: TunnelHandle,
    receiver: AbortOnDropHandle<()>,
    courier: AbortOnDropHandle<()>,
}

impl Tunnel {
    pub async fn start(
        peer: &Peer,
        endpoint: SocketAddr,
        stun: Option<SocketAddr>,
        local_ip: IpAddr,
        secret: StaticSecret,
        inbox: Inbox,
        courier: Courier,
    ) -> Result<Self> {
        let peer_ip: IpAddr = peer
            .allowed_ip
            .parse()
            .map_err(|_| Error::invalid("invalid contact address"))?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let receive_port = listener.local_addr()?.port();
        let send_port = free_port().await?;

        let config = Config {
            port_forwards: vec![forward(
                SocketAddr::new(Ipv4Addr::LOCALHOST.into(), send_port),
                SocketAddr::new(peer_ip, PEER_PORT),
                false,
            )],
            remote_port_forwards: vec![forward(
                SocketAddr::new(local_ip, PEER_PORT),
                SocketAddr::new(Ipv4Addr::LOCALHOST.into(), receive_port),
                true,
            )],
            private_key: Arc::new(secret),
            endpoint_public_key: Arc::new(PublicKey::from(decode_key(&peer.public_key)?)),
            preshared_key: None,
            endpoint_addr: endpoint,
            stun_server: stun,
            endpoint_bind_addr: SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), peer.listen_port),
            source_peer_ip: local_ip,
            keepalive_seconds: Some(KEEPALIVE_SECONDS),
            max_transmission_unit: MTU,
            log: String::new(),
            warnings: vec![],
            pcap_file: None,
        };

        let wireguard = start_wireguard(config).await?;
        let receiver = AbortOnDropHandle::new(tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, inbox.router()).await {
                log::error!("receiver stopped: {error}");
            }
        }));
        let (outbox, queue) = mpsc::unbounded_channel();
        let courier = AbortOnDropHandle::new(tokio::spawn(courier.run(send_port, queue)));
        Ok(Self {
            outbox,
            wireguard,
            receiver,
            courier,
        })
    }

    pub fn mapped(&self) -> watch::Receiver<Option<SocketAddr>> {
        self.wireguard.mapped()
    }

    pub async fn probe(&self, address: SocketAddr) {
        if let Err(error) = self.wireguard.probe(address).await {
            log::debug!("probe of {address} failed: {error}");
        }
    }

    pub fn send(&self, message: Message) {
        let _ = self.outbox.send(message);
    }

    pub async fn stop(self) {
        drop(self.courier);
        drop(self.receiver);
        self.wireguard.stop().await;
    }
}

pub async fn resolve(endpoint: &str) -> Result<SocketAddr> {
    timeout(LOOKUP_TIMEOUT, lookup_host(endpoint))
        .await
        .map_err(|_| Error::invalid("the endpoint did not resolve in time"))??
        .next()
        .ok_or_else(|| Error::invalid("the endpoint does not resolve"))
}

async fn start_wireguard(config: Config) -> Result<TunnelHandle> {
    let dual_stack = Config {
        endpoint_addr: to_dual_stack(config.endpoint_addr),
        stun_server: config.stun_server.map(to_dual_stack),
        endpoint_bind_addr: SocketAddr::new(
            Ipv6Addr::UNSPECIFIED.into(),
            config.endpoint_bind_addr.port(),
        ),
        ..config.clone()
    };
    match onetun::start_tunnels(dual_stack, Bus::default()).await {
        Err(_) if config.endpoint_addr.is_ipv4() => {
            Ok(onetun::start_tunnels(config, Bus::default()).await?)
        }
        outcome => Ok(outcome?),
    }
}

pub fn to_dual_stack(address: SocketAddr) -> SocketAddr {
    match address.ip() {
        IpAddr::V4(ip) => SocketAddr::new(ip.to_ipv6_mapped().into(), address.port()),
        IpAddr::V6(_) => address,
    }
}

fn forward(source: SocketAddr, destination: SocketAddr, remote: bool) -> PortForwardConfig {
    PortForwardConfig {
        source,
        destination,
        protocol: PortProtocol::Tcp,
        remote,
    }
}

async fn free_port() -> Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    Ok(listener.local_addr()?.port())
}
