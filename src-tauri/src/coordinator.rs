use std::net::SocketAddr;
use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder, Url};
use serde::Deserialize;
use serde_json::json;
use tokio::net::lookup_host;
use tokio::time::timeout;

use crate::error::{Error, Result};
use crate::profile::Profile;

const STUN_PORT: u16 = 49369;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
struct Located {
    endpoint: String,
}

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
    let url = Some(profile.coordinator_url.trim().trim_end_matches('/'))
        .filter(|url| !url.is_empty())
        .ok_or_else(|| Error::invalid("no coordination server configured"))?;
    Ok(client.request(method, format!("{url}{path}")))
}

pub async fn stun_server(profile: &Profile) -> Option<SocketAddr> {
    let target = match profile.stun_server.trim() {
        "" => {
            let url = Url::parse(profile.coordinator_url.trim()).ok()?;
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

pub async fn endpoint_of(client: &Client, profile: &Profile, public_key: &str) -> Result<String> {
    let located: Located = request(client, profile, Method::POST, "/get_endpoint")?
        .json(&json!({ "public_key": public_key }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(located.endpoint)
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
