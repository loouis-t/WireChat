use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

use tokio::time::timeout;

use futures_util::future::join_all;
use reqwest::Client;
use sqlx::SqlitePool;
use tokio::sync::{Mutex, RwLock, broadcast};
use wirechat_server::rendezvous::{Entry, Exchange};

use crate::address;
use crate::coordinator;
use crate::courier::Courier;
use crate::db::{self, Conversation, Message, Peer};
use crate::error::{Error, Result};
use crate::inbox::Inbox;
use crate::invite::{Invite, endpoint_port, join_host_port, validate_endpoint};
use crate::profile::{Profile, ProfileView, Stored};
use crate::rendezvous::Channel;
use crate::tunnel::{self, Tunnel};

const EVENT_CAPACITY: usize = 256;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MAPPING_WAIT: Duration = Duration::from_secs(3);
const MEETING_PERIOD: Duration = Duration::from_secs(20);

type Tunnels = HashMap<String, Tunnel>;

pub struct Engine {
    dir: PathBuf,
    db: SqlitePool,
    stored: RwLock<Stored>,
    tunnels: Mutex<Tunnels>,
    sightings: Mutex<HashMap<String, u64>>,
    events: broadcast::Sender<Message>,
    local: Client,
    remote: Client,
}

impl Engine {
    pub async fn open(dir: &Path) -> Result<Arc<Self>> {
        tokio::fs::create_dir_all(dir).await?;
        let engine = Arc::new(Self {
            dir: dir.to_path_buf(),
            db: db::connect(&dir.join("wirechat.sqlite")).await?,
            stored: RwLock::new(Stored::load_or_create(dir).await?),
            tunnels: Mutex::default(),
            sightings: Mutex::default(),
            events: broadcast::channel(EVENT_CAPACITY).0,
            local: Client::builder()
                .no_proxy()
                .timeout(REQUEST_TIMEOUT)
                .build()?,
            remote: Client::builder().timeout(REQUEST_TIMEOUT).build()?,
        });
        engine.restart_all();
        tokio::spawn(meet_forever(Arc::downgrade(&engine)));
        Ok(engine)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Message> {
        self.events.subscribe()
    }

    pub async fn profile(&self) -> Result<ProfileView> {
        self.stored.read().await.view()
    }

    pub async fn update_profile(self: &Arc<Self>, profile: Profile) -> Result<ProfileView> {
        profile.validate()?;
        let (view, address_changed) = {
            let mut stored = self.stored.write().await;
            let address_changed = stored.profile.interface_ip != profile.interface_ip;
            stored.profile = profile;
            stored.save(&self.dir).await?;
            (stored.view()?, address_changed)
        };
        if address_changed {
            self.restart_all();
        }
        Ok(view)
    }

    pub async fn regenerate_identity(self: &Arc<Self>) -> Result<ProfileView> {
        let view = {
            let mut stored = self.stored.write().await;
            stored.regenerate();
            stored.save(&self.dir).await?;
            stored.view()?
        };
        self.restart_all();
        Ok(view)
    }

    pub async fn detect_public_host(&self) -> Result<String> {
        let profile = self.stored.read().await.profile.clone();
        address::detect(&self.remote, &profile).await
    }

    pub async fn conversations(&self) -> Result<Vec<Conversation>> {
        db::conversations(&self.db).await
    }

    pub async fn messages(&self, peer_key: &str) -> Result<Vec<Message>> {
        db::messages(&self.db, peer_key).await
    }

    pub async fn add_peer(&self, invite: Invite) -> Result<Peer> {
        invite.validate()?;
        let own_address = self.stored.read().await.profile.interface_ip;
        if invite.allowed_ip == own_address {
            return Err(Error::invalid(
                "this contact has the same WireGuard address as you: one of you must regenerate its identity in the settings",
            ));
        }
        let peer = Peer {
            public_key: invite.public_key,
            name: invite.name,
            endpoint: invite.endpoint,
            allowed_ip: invite.allowed_ip.to_string(),
            listen_port: self.listen_port_for(invite.bind_port).await?,
            their_port: invite.port,
        };
        db::insert_peer(&self.db, &peer).await?;
        if let Err(error) = self.ensure_tunnel(&peer, false).await {
            log::warn!("{} is unreachable for now: {error}", peer.name);
        }
        Ok(peer)
    }

    pub async fn remove_peer(&self, public_key: &str) -> Result<()> {
        if let Some(tunnel) = self.tunnels.lock().await.remove(public_key) {
            tunnel.stop().await;
        }
        db::delete_peer(&self.db, public_key).await
    }

    pub async fn set_endpoint(&self, public_key: &str, endpoint: &str) -> Result<Peer> {
        let endpoint = endpoint.trim();
        validate_endpoint(endpoint)?;
        let peer = db::update_endpoint(&self.db, public_key, endpoint).await?;
        self.ensure_tunnel(&peer, true).await?;
        Ok(peer)
    }

    pub async fn send(&self, peer_key: &str, content: &str) -> Result<Message> {
        let content = db::clean_content(content)?;
        let peer = db::peer(&self.db, peer_key).await?;
        let message = db::insert_outgoing(&self.db, peer_key, content).await?;
        let sent = self
            .tunnels
            .lock()
            .await
            .get(peer_key)
            .map(|tunnel| tunnel.send(message.clone()))
            .is_some();
        if !sent && let Err(error) = self.ensure_tunnel(&peer, false).await {
            log::warn!("{} is unreachable for now: {error}", peer.name);
        }
        Ok(message)
    }

    async fn listen_port_for(&self, requested: Option<u16>) -> Result<u16> {
        let base_port = self.stored.read().await.profile.base_port;
        let Some(port) = requested else {
            return db::next_listen_port(&self.db, base_port).await;
        };
        if port < base_port || db::port_in_use(&self.db, port).await? {
            return Err(Error::invalid(
                "the port this contact connects to is already used by another contact: ask for a new configuration",
            ));
        }
        Ok(port)
    }

    pub async fn my_invite(&self, for_peer: Option<&str>) -> Result<String> {
        let (profile, public_key) = {
            let stored = self.stored.read().await;
            (stored.profile.clone(), stored.public_key()?)
        };
        let (port, bind_port, mapped) = match for_peer {
            Some(key) => {
                let peer = db::peer(&self.db, key).await?;
                (
                    peer.listen_port,
                    peer.their_port.or(endpoint_port(&peer.endpoint)),
                    self.mapped_by_tunnel(key).await,
                )
            }
            None => {
                let port = db::next_listen_port(&self.db, profile.base_port).await?;
                (port, None, address::mapped_for_port(&profile, port).await)
            }
        };
        let endpoint = match (profile.public_host.trim(), mapped) {
            ("", Some(mapped)) => {
                SocketAddr::new(mapped.ip().to_canonical(), mapped.port()).to_string()
            }
            ("", None) => join_host_port(&address::detect(&self.remote, &profile).await?, port),
            (configured, _) => join_host_port(configured, port),
        };
        Ok(Invite {
            name: profile.display_name.trim().to_string(),
            public_key,
            endpoint,
            allowed_ip: profile.interface_ip,
            port: Some(port),
            bind_port,
        }
        .to_string())
    }

    async fn mapped_by_tunnel(&self, public_key: &str) -> Option<SocketAddr> {
        let mut mapped = self.tunnels.lock().await.get(public_key)?.mapped();
        timeout(MAPPING_WAIT, mapped.wait_for(Option::is_some))
            .await
            .ok()?
            .ok()?
            .as_ref()
            .copied()
    }

    fn restart_all(self: &Arc<Self>) {
        let engine = Arc::clone(self);
        tokio::spawn(async move {
            engine.stop_all().await;
            engine.start_all().await;
        });
    }

    pub async fn meet(&self) -> Result<()> {
        let (profile, secret) = {
            let stored = self.stored.read().await;
            (stored.profile.clone(), stored.secret()?)
        };
        if profile.coordinator().is_none() {
            return Ok(());
        }
        let channels: Vec<(String, Channel, Option<SocketAddr>)> = {
            let tunnels = self.tunnels.lock().await;
            tunnels
                .iter()
                .filter_map(|(key, tunnel)| {
                    let channel = Channel::between(&secret, key).ok()?;
                    Some((key.clone(), channel, *tunnel.mapped().borrow()))
                })
                .collect()
        };
        let now = chrono::Utc::now().timestamp_millis() as u64;
        let publish = channels
            .iter()
            .filter_map(|(_, channel, mapped)| {
                let blob = channel.seal(now, (*mapped)?).ok()?;
                Some(Entry {
                    id: channel.mine().to_string(),
                    blob,
                })
            })
            .collect();
        let fetch = channels
            .iter()
            .map(|(_, channel, _)| channel.theirs().to_string())
            .collect();
        let found = coordinator::rendezvous(&self.remote, &profile, &Exchange { publish, fetch })
            .await?
            .found;
        for (peer_key, channel, _) in &channels {
            let Some((counter, address)) = found
                .iter()
                .find(|entry| entry.id == channel.theirs())
                .and_then(|entry| channel.open(&entry.blob))
            else {
                continue;
            };
            let mut sightings = self.sightings.lock().await;
            if sightings.get(peer_key).is_some_and(|last| *last >= counter) {
                continue;
            }
            sightings.insert(peer_key.clone(), counter);
            drop(sightings);
            if let Some(tunnel) = self.tunnels.lock().await.get(peer_key) {
                tunnel.probe(address).await;
            }
        }
        Ok(())
    }

    async fn start_all(&self) {
        let peers = match db::peers(&self.db).await {
            Ok(peers) => peers,
            Err(error) => return log::error!("could not list the contacts: {error}"),
        };
        join_all(peers.iter().map(|peer| async move {
            if let Err(error) = self.ensure_tunnel(peer, false).await {
                log::error!("tunnel to {} did not start: {error}", peer.name);
            }
        }))
        .await;
    }

    async fn stop_all(&self) {
        let mut tunnels = self.tunnels.lock().await;
        join_all(tunnels.drain().map(|(_, tunnel)| tunnel.stop())).await;
    }

    async fn ensure_tunnel(&self, peer: &Peer, restart: bool) -> Result<()> {
        let endpoint = tunnel::resolve(&peer.endpoint).await?;
        let (profile, secret) = {
            let stored = self.stored.read().await;
            (stored.profile.clone(), stored.secret()?)
        };
        let stun = coordinator::stun_server(&profile).await;
        let mut tunnels = self.tunnels.lock().await;
        if restart && let Some(previous) = tunnels.remove(&peer.public_key) {
            previous.stop().await;
        }
        if tunnels.contains_key(&peer.public_key) {
            return Ok(());
        }
        let inbox = Inbox {
            db: self.db.clone(),
            peer_key: peer.public_key.clone(),
            events: self.events.clone(),
        };
        let courier = Courier {
            db: self.db.clone(),
            events: self.events.clone(),
            http: self.local.clone(),
        };
        let tunnel = Tunnel::start(
            peer,
            endpoint,
            stun,
            profile.interface_ip,
            secret,
            inbox,
            courier,
        )
        .await?;
        for message in db::undelivered(&self.db, &peer.public_key).await? {
            tunnel.send(message);
        }
        tunnels.insert(peer.public_key.clone(), tunnel);
        Ok(())
    }
}

async fn meet_forever(engine: Weak<Engine>) {
    let mut ticker = tokio::time::interval(MEETING_PERIOD);
    ticker.tick().await;
    loop {
        ticker.tick().await;
        let Some(engine) = engine.upgrade() else {
            return;
        };
        if let Err(error) = engine.meet().await {
            log::debug!("rendezvous failed: {error}");
        }
    }
}
