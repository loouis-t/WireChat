mod endpoints;
mod limiter;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{ConnectInfo, DefaultBodyLimit, Extension, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::RwLock;
use tower::limit::ConcurrencyLimitLayer;

use limiter::Limiter;
use wirechat_server::rendezvous::{self, Store};
use wirechat_server::stun;

const REFRESH_PERIOD: Duration = Duration::from_secs(10);
const PRUNE_PERIOD: Duration = Duration::from_secs(60);
const PORT: u16 = 49369;
const MAX_BODY: usize = 1024;
const MAX_IN_FLIGHT: usize = 512;

#[derive(Default)]
struct Shared {
    endpoints: RwLock<HashMap<String, String>>,
    rendezvous: Arc<Store>,
    limiter: Limiter,
}

type AppState = Arc<Shared>;

#[derive(Clone, Copy)]
struct Caller(IpAddr);

#[derive(Deserialize)]
struct Lookup {
    public_key: String,
}

#[derive(Serialize)]
struct Found {
    endpoint: String,
}

#[derive(Serialize)]
struct Seen {
    ip: String,
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn forwarded_for(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get("x-forwarded-for")?
        .to_str()
        .ok()?
        .rsplit(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

fn from_internal_network(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

async fn identify(
    State(shared): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let forwarded = from_internal_network(peer.ip())
        .then(|| forwarded_for(request.headers()))
        .flatten();
    let ip = forwarded.unwrap_or(peer.ip()).to_canonical();
    if !shared.limiter.allow(ip) {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    request.extensions_mut().insert(Caller(ip));
    Ok(next.run(request).await)
}

async fn refresh_forever(interface: String, shared: AppState) {
    let mut ticker = tokio::time::interval(REFRESH_PERIOD);
    loop {
        ticker.tick().await;
        match endpoints::of_interface(&interface).await {
            Ok(fresh) => *shared.endpoints.write().await = fresh,
            Err(error) => log::error!("could not read the endpoints of {interface}: {error}"),
        }
    }
}

async fn prune_forever(shared: AppState) {
    let mut ticker = tokio::time::interval(PRUNE_PERIOD);
    loop {
        ticker.tick().await;
        shared.limiter.prune();
        shared.rendezvous.prune();
    }
}

async fn bind_stun() -> std::io::Result<UdpSocket> {
    if let Some(address) = setting("STUN_BIND") {
        return UdpSocket::bind(address).await;
    }
    match UdpSocket::bind(("::", PORT)).await {
        Ok(socket) => Ok(socket),
        Err(_) => UdpSocket::bind(("0.0.0.0", PORT)).await,
    }
}

async fn serve_stun(socket: UdpSocket, shared: AppState) {
    let mut buffer = [0u8; 1024];
    loop {
        let Ok((size, from)) = socket.recv_from(&mut buffer).await else {
            continue;
        };
        if !shared.limiter.allow(from.ip().to_canonical()) {
            continue;
        }
        if let Some(response) = stun::answer(&buffer[..size], from) {
            let _ = socket.send_to(&response, from).await;
        }
    }
}

async fn get_endpoint(
    State(shared): State<AppState>,
    Json(lookup): Json<Lookup>,
) -> Result<Json<Found>, StatusCode> {
    shared
        .endpoints
        .read()
        .await
        .get(&lookup.public_key)
        .map(|endpoint| {
            Json(Found {
                endpoint: endpoint.clone(),
            })
        })
        .ok_or(StatusCode::NOT_FOUND)
}

async fn whoami(Extension(Caller(ip)): Extension<Caller>) -> Json<Seen> {
    Json(Seen { ip: ip.to_string() })
}

fn router(shared: AppState, lookups: bool) -> Router {
    let routes = Router::new().route("/whoami", get(whoami));
    let routes = if lookups {
        routes.route("/get_endpoint", post(get_endpoint))
    } else {
        routes
    };
    routes
        .merge(rendezvous::routes(shared.rendezvous.clone()))
        .layer(middleware::from_fn_with_state(shared.clone(), identify))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(ConcurrencyLimitLayer::new(MAX_IN_FLIGHT))
        .with_state(shared)
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    env_logger::init();
    let shared = AppState::default();
    tokio::spawn(prune_forever(shared.clone()));
    tokio::spawn(serve_stun(bind_stun().await?, shared.clone()));
    let interface = setting("WG_INTERFACE");
    if let Some(interface) = interface.clone() {
        let first = endpoints::of_interface(&interface).await.map_err(|error| {
            std::io::Error::other(format!(
                "WG_INTERFACE={interface} is set but `wg show` failed ({error}): it needs wireguard-tools and that interface on the host, so it cannot work in the container image"
            ))
        })?;
        *shared.endpoints.write().await = first;
        tokio::spawn(refresh_forever(interface, shared.clone()));
    }
    let app = router(shared, interface.is_some());
    let listener =
        TcpListener::bind(setting("BIND_ADDRESS").unwrap_or_else(|| format!("0.0.0.0:{PORT}")))
            .await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn serve() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let shared = AppState::default();
        let app = router(shared, true).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await });
        url
    }

    async fn whoami_through(url: &str, forwarded: Option<&str>) -> reqwest::Response {
        let request = reqwest::Client::new().get(format!("{url}/whoami"));
        match forwarded {
            Some(chain) => request.header("x-forwarded-for", chain),
            None => request,
        }
        .send()
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn a_proxy_on_the_internal_network_is_trusted_for_the_caller_address() {
        let url = serve().await;
        let seen: serde_json::Value = whoami_through(&url, None).await.json().await.unwrap();
        assert_eq!(seen["ip"], "127.0.0.1");
        let seen: serde_json::Value = whoami_through(&url, Some("6.6.6.6, 198.51.100.7"))
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(seen["ip"], "198.51.100.7");
    }

    #[test]
    fn only_internal_addresses_may_speak_for_someone_else() {
        for internal in [
            "127.0.0.1",
            "10.0.0.5",
            "172.18.0.2",
            "192.168.1.9",
            "::1",
            "fd00::2",
        ] {
            assert!(
                from_internal_network(internal.parse().unwrap()),
                "{internal}"
            );
        }
        for external in ["203.0.113.5", "8.8.8.8", "2001:db8::1"] {
            assert!(
                !from_internal_network(external.parse().unwrap()),
                "{external}"
            );
        }
    }

    #[tokio::test]
    async fn a_caller_is_throttled_and_bodies_are_capped() {
        let url = serve().await;
        let mut last = 200;
        for _ in 0..70 {
            last = whoami_through(&url, None).await.status().as_u16();
        }
        assert_eq!(last, 429);

        let url = serve().await;
        let oversized = reqwest::Client::new()
            .post(format!("{url}/get_endpoint"))
            .json(&serde_json::json!({ "public_key": "k".repeat(4096) }))
            .send()
            .await
            .unwrap();
        assert_eq!(oversized.status().as_u16(), 413);
    }

    #[tokio::test]
    async fn the_rendezvous_accepts_a_batch_that_the_other_routes_would_refuse() {
        let url = serve().await;
        let publish: Vec<_> = (0..40)
            .map(|index| serde_json::json!({ "id": format!("{index:032x}"), "blob": "x".repeat(400) }))
            .collect();
        let client = reqwest::Client::new();
        let stored = client
            .post(format!("{url}/rendezvous"))
            .json(&serde_json::json!({ "publish": publish, "fetch": [format!("{:032x}", 7)] }))
            .send()
            .await
            .unwrap();
        assert_eq!(stored.status().as_u16(), 200);
        let found: serde_json::Value = stored.json().await.unwrap();
        assert_eq!(found["found"].as_array().unwrap().len(), 1);
    }
}
