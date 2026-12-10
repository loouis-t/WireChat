use std::net::SocketAddr;
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tempfile::TempDir;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::broadcast::Receiver;
use tokio::time::timeout;
use wirechat_lib::{Engine, Error, Invite, Message, Profile};

const PATIENCE: Duration = Duration::from_secs(30);

struct Node {
    engine: Arc<Engine>,
    _dir: TempDir,
}

impl Deref for Node {
    type Target = Arc<Engine>;

    fn deref(&self) -> &Self::Target {
        &self.engine
    }
}

async fn node(address: &str, base_port: u16, host: &str) -> Node {
    let _ = env_logger::builder().is_test(true).try_init();
    let dir = TempDir::new().unwrap();
    let engine = Engine::open(dir.path()).await.unwrap();
    engine
        .update_profile(Profile {
            display_name: address.into(),
            interface_ip: address.parse().unwrap(),
            public_host: host.into(),
            base_port,
            ..Profile::default()
        })
        .await
        .unwrap();
    Node { engine, _dir: dir }
}

async fn invite_of(engine: &Engine, for_peer: Option<&str>) -> Invite {
    engine.my_invite(for_peer).await.unwrap().parse().unwrap()
}

async fn next_matching(
    events: &mut Receiver<Message>,
    wanted: impl Fn(&Message) -> bool,
) -> Message {
    timeout(PATIENCE, async {
        loop {
            let message = events.recv().await.unwrap();
            if wanted(&message) {
                return message;
            }
        }
    })
    .await
    .expect("the expected event never arrived")
}

async fn incoming(events: &mut Receiver<Message>) -> Message {
    next_matching(events, |message| !message.outgoing).await
}

async fn befriend(first: &Engine, second: &Engine) -> (String, String) {
    let (invite_of_first, invite_of_second) =
        (invite_of(first, None).await, invite_of(second, None).await);
    first.add_peer(invite_of_second.clone()).await.unwrap();
    second.add_peer(invite_of_first.clone()).await.unwrap();
    (invite_of_first.public_key, invite_of_second.public_key)
}

async fn exchange_between(host_a: &str, host_b: &str, ports: (u16, u16)) {
    let a = node("10.8.0.1", ports.0, host_a).await;
    let b = node("10.8.0.2", ports.1, host_b).await;
    let (key_a, key_b) = befriend(&a, &b).await;
    let (mut events_a, mut events_b) = (a.subscribe(), b.subscribe());

    let sent = a.send(&key_b, "there").await.unwrap();
    assert!(sent.outgoing && !sent.delivered);
    let received = incoming(&mut events_b).await;
    assert_eq!(
        (received.content.as_str(), received.peer_key.as_str()),
        ("there", key_a.as_str())
    );
    let delivered = next_matching(&mut events_a, |m| m.outgoing).await;
    assert!(delivered.delivered && delivered.id == sent.id);

    b.send(&key_a, "and back").await.unwrap();
    assert_eq!(incoming(&mut events_a).await.content, "and back");
    assert_eq!(a.messages(&key_b).await.unwrap().len(), 2);
    assert_eq!(b.messages(&key_a).await.unwrap().len(), 2);
}

#[tokio::test]
async fn messages_travel_through_the_tunnel_in_both_directions() {
    exchange_between("127.0.0.1", "127.0.0.1", (42110, 42210)).await;
}

#[tokio::test]
async fn both_peers_can_use_ipv6() {
    exchange_between("::1", "::1", (43110, 43210)).await;
}

#[tokio::test]
async fn an_ipv4_peer_and_an_ipv6_peer_can_talk() {
    exchange_between("127.0.0.1", "::1", (43310, 43410)).await;
}

#[tokio::test]
async fn a_second_message_from_the_same_sender_is_kept() {
    let a = node("10.8.0.1", 42310, "127.0.0.1").await;
    let b = node("10.8.0.2", 42410, "127.0.0.1").await;
    let (_, key_b) = befriend(&a, &b).await;
    let mut events_b = b.subscribe();

    for text in ["one", "two", "three"] {
        a.send(&key_b, text).await.unwrap();
    }
    for _ in 0..3 {
        incoming(&mut events_b).await;
    }
    let stored = b.conversations().await.unwrap();
    assert_eq!(stored[0].last_message.as_deref(), Some("three"));
}

#[tokio::test]
async fn a_fresh_engine_gets_its_own_address_and_can_regenerate_its_identity() {
    let dir = TempDir::new().unwrap();
    let engine = Engine::open(dir.path()).await.unwrap();
    let first = engine.profile().await.unwrap();
    assert!(first.profile.interface_ip.to_string().starts_with("10."));

    let second = engine.regenerate_identity().await.unwrap();
    assert_ne!(first.public_key, second.public_key);
    assert_ne!(first.profile.interface_ip, second.profile.interface_ip);

    let reopened = Engine::open(dir.path()).await.unwrap();
    assert_eq!(
        reopened.profile().await.unwrap().public_key,
        second.public_key
    );
}

#[tokio::test]
async fn a_contact_with_the_same_address_is_refused_and_duplicates_are_too() {
    let a = node("10.8.0.1", 42510, "127.0.0.1").await;
    let b = node("10.8.0.1", 42610, "127.0.0.1").await;
    assert!(matches!(
        a.add_peer(invite_of(&b, None).await).await,
        Err(Error::Invalid(_))
    ));

    let c = node("10.8.0.3", 42710, "127.0.0.1").await;
    let invite_of_c = invite_of(&c, None).await;
    a.add_peer(invite_of_c.clone()).await.unwrap();
    assert!(matches!(
        a.add_peer(invite_of_c).await,
        Err(Error::DuplicatePeer)
    ));
}

#[tokio::test]
async fn the_public_address_is_detected_through_the_coordination_server() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    let app = Router::new().route(
        "/whoami",
        get(|| async { Json(json!({ "ip": "203.0.113.9" })) }),
    );
    tokio::spawn(async move { axum::serve(server, app).await });

    let dir = TempDir::new().unwrap();
    let engine = Engine::open(dir.path()).await.unwrap();
    let mut profile = engine.profile().await.unwrap().profile;
    profile.coordinator_url = url;
    engine.update_profile(profile).await.unwrap();

    assert_eq!(engine.detect_public_host().await.unwrap(), "203.0.113.9");
    assert!(
        invite_of(&engine, None)
            .await
            .endpoint
            .starts_with("203.0.113.9:")
    );
}

#[tokio::test]
async fn updating_an_endpoint_restarts_the_tunnel_on_the_same_port() {
    let a = node("10.8.0.1", 42710, "127.0.0.1").await;
    let b = node("10.8.0.2", 42810, "127.0.0.1").await;
    let (key_a, key_b) = befriend(&a, &b).await;

    a.set_endpoint(&key_b, "127.0.0.1:42810").await.unwrap();
    a.set_endpoint(&key_b, "localhost:42810").await.unwrap();
    assert!(a.set_endpoint(&key_b, "nonsense").await.is_err());
    assert!(a.set_endpoint("unknown", "127.0.0.1:1").await.is_err());

    let mut events_b = b.subscribe();
    a.send(&key_b, "after restart").await.unwrap();
    let received = incoming(&mut events_b).await;
    assert_eq!(
        (received.content.as_str(), received.peer_key.as_str()),
        ("after restart", key_a.as_str())
    );
}

#[tokio::test]
async fn messages_queued_for_an_unresolvable_contact_leave_once_its_address_is_fixed() {
    let a = node("10.8.0.1", 43510, "127.0.0.1").await;
    let b = node("10.8.0.2", 43610, "127.0.0.1").await;
    let (invite_of_a, invite_of_b) = (invite_of(&a, None).await, invite_of(&b, None).await);

    a.add_peer(Invite {
        endpoint: "nowhere.invalid:43610".into(),
        ..invite_of_b.clone()
    })
    .await
    .unwrap();
    b.add_peer(invite_of_a).await.unwrap();
    let mut events_b = b.subscribe();

    let queued = a
        .send(&invite_of_b.public_key, "queued while offline")
        .await
        .unwrap();
    assert!(!queued.delivered);

    a.set_endpoint(&invite_of_b.public_key, &invite_of_b.endpoint)
        .await
        .unwrap();
    assert_eq!(
        incoming(&mut events_b).await.content,
        "queued while offline"
    );
}

#[tokio::test]
async fn a_reply_tells_which_port_to_listen_on() {
    let a = node("10.8.0.1", 44110, "127.0.0.1").await;
    let b = node("10.8.0.2", 44210, "127.0.0.1").await;
    let x = node("10.8.0.3", 44310, "127.0.0.1").await;

    let shared = invite_of(&a, None).await;
    assert!(shared.endpoint.ends_with(":44110") && shared.bind_port.is_none());
    b.add_peer(shared.clone()).await.unwrap();
    let reply = invite_of(&b, Some(&shared.public_key)).await;
    assert_eq!(reply.bind_port, Some(44110));
    assert!(reply.endpoint.ends_with(":44210"));

    let added = a.add_peer(reply.clone()).await.unwrap();
    a.add_peer(invite_of(&x, None).await).await.unwrap();
    assert_eq!(added.listen_port, 44110);

    let mut events_b = b.subscribe();
    a.send(&reply.public_key, "reachable").await.unwrap();
    assert_eq!(incoming(&mut events_b).await.content, "reachable");
}

#[tokio::test]
async fn a_reply_for_a_port_already_taken_is_refused() {
    let a = node("10.8.0.1", 44710, "127.0.0.1").await;
    let b = node("10.8.0.2", 44810, "127.0.0.1").await;
    let x = node("10.8.0.3", 44910, "127.0.0.1").await;

    let shared = invite_of(&a, None).await;
    b.add_peer(shared.clone()).await.unwrap();
    let reply = invite_of(&b, Some(&shared.public_key)).await;
    a.add_peer(invite_of(&x, None).await).await.unwrap();
    assert!(a.add_peer(reply).await.is_err());
}

async fn stun_shifting_ports_by(shift: u16) -> String {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        let mut buffer = [0u8; 512];
        loop {
            let (size, from) = socket.recv_from(&mut buffer).await.unwrap();
            let seen = SocketAddr::new(from.ip(), from.port() + shift);
            if let Some(response) = wirechat_server::stun::answer(&buffer[..size], seen) {
                socket.send_to(&response, from).await.unwrap();
            }
        }
    });
    address
}

async fn using_stun(engine: &Arc<Engine>, server: &str) {
    let mut profile = engine.profile().await.unwrap().profile;
    profile.stun_server = server.into();
    engine.update_profile(profile).await.unwrap();
}

#[tokio::test]
async fn invitations_advertise_the_address_the_stun_server_saw() {
    let a = node("10.8.0.1", 45110, "").await;
    let b = node("10.8.0.2", 45210, "").await;
    let server = stun_shifting_ports_by(1000).await;
    using_stun(&a, &server).await;
    using_stun(&b, &server).await;

    let shared = invite_of(&a, None).await;
    assert_eq!(shared.endpoint, "127.0.0.1:46110");
    assert_eq!(shared.port, Some(45110));

    b.add_peer(shared.clone()).await.unwrap();
    let reply = invite_of(&b, Some(&shared.public_key)).await;
    assert_eq!(reply.endpoint, "127.0.0.1:46210");
    assert_eq!(reply.port, Some(45210));
    assert_eq!(reply.bind_port, Some(45110));
}

#[tokio::test]
async fn a_contact_with_a_stale_address_is_found_again_when_it_answers() {
    let a = node("10.8.0.1", 45310, "127.0.0.1").await;
    let b = node("10.8.0.2", 45410, "127.0.0.1").await;
    let (invite_of_a, invite_of_b) = (invite_of(&a, None).await, invite_of(&b, None).await);
    let (key_a, key_b) = (
        invite_of_a.public_key.clone(),
        invite_of_b.public_key.clone(),
    );

    b.add_peer(Invite {
        endpoint: "127.0.0.1:45999".into(),
        ..invite_of_a
    })
    .await
    .unwrap();
    a.add_peer(invite_of_b).await.unwrap();
    let (mut events_a, mut events_b) = (a.subscribe(), b.subscribe());

    a.send(&key_b, "ping").await.unwrap();
    incoming(&mut events_b).await;
    b.send(&key_a, "pong").await.unwrap();
    assert_eq!(incoming(&mut events_a).await.content, "pong");
}

async fn rendezvous_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = wirechat_server::rendezvous::routes::<()>(Arc::default());
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

async fn using_coordination(engine: &Arc<Engine>, coordinator: &str, stun: &str) {
    let mut profile = engine.profile().await.unwrap().profile;
    profile.coordinator_url = coordinator.into();
    profile.stun_server = stun.into();
    engine.update_profile(profile).await.unwrap();
}

#[tokio::test]
async fn contacts_who_both_lost_each_others_address_meet_again_through_the_rendezvous() {
    let a = node("10.8.0.1", 45510, "127.0.0.1").await;
    let b = node("10.8.0.2", 45610, "127.0.0.1").await;
    let (coordinator, stun) = (rendezvous_server().await, stun_shifting_ports_by(0).await);
    using_coordination(&a, &coordinator, &stun).await;
    using_coordination(&b, &coordinator, &stun).await;

    let (invite_of_a, invite_of_b) = (invite_of(&a, None).await, invite_of(&b, None).await);
    let key_b = invite_of_b.public_key.clone();
    a.add_peer(Invite {
        endpoint: "127.0.0.1:45999".into(),
        ..invite_of_b
    })
    .await
    .unwrap();
    b.add_peer(Invite {
        endpoint: "127.0.0.1:45998".into(),
        ..invite_of_a
    })
    .await
    .unwrap();
    let mut events_b = b.subscribe();
    a.send(&key_b, "found you").await.unwrap();

    assert!(
        timeout(Duration::from_secs(4), incoming(&mut events_b))
            .await
            .is_err(),
        "the message must not get through without the rendezvous"
    );

    let meetings = async {
        loop {
            a.meet().await.unwrap();
            b.meet().await.unwrap();
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    };
    let received = tokio::select! {
        message = incoming(&mut events_b) => message,
        () = meetings => unreachable!(),
    };
    assert_eq!(received.content, "found you");
}
