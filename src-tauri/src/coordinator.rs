use std::net::SocketAddr;
use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder};
use serde::Deserialize;
use tokio::net::lookup_host;
use tokio::time::timeout;

use wirechat_server::rendezvous::{Exchange, Found};

use crate::error::{Error, Result};
use crate::profile::Profile;

const STUN_PORT: u16 = 49369;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
struct Seen {
    ip: String,
}

fn request(
    client: &Client,
    profile: &Profile,
    method: Method,
    path: &str,
) -> Result<RequestBuilder> {
    let base = profile
        .coordinator()
        .ok_or_else(|| Error::invalid("no valid coordination server configured"))?;
    Ok(client.request(
        method,
        format!("{}{path}", base.as_str().trim_end_matches('/')),
    ))
}

pub async fn stun_server(profile: &Profile) -> Option<SocketAddr> {
    let target = match profile.stun_server.trim() {
        "" => {
            let url = profile.coordinator()?;
            format!("{}:{STUN_PORT}", url.host_str()?)
        }
        configured => configured.to_string(),
    };
    let found: Vec<SocketAddr> = timeout(LOOKUP_TIMEOUT, lookup_host(target))
        .await
        .ok()?
        .ok()?
        .collect();
    found
        .iter()
        .find(|address| address.is_ipv4())
        .or(found.first())
        .copied()
}

pub async fn my_address(client: &Client, profile: &Profile) -> Result<String> {
    let seen: Seen = request(client, profile, Method::GET, "/whoami")?
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(seen.ip)
}

pub async fn rendezvous(client: &Client, profile: &Profile, exchange: &Exchange) -> Result<Found> {
    Ok(request(client, profile, Method::POST, "/rendezvous")?
        .json(exchange)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}
