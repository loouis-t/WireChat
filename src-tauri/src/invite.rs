use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::profile::decode_key;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Invite {
    pub name: String,
    pub public_key: String,
    pub endpoint: String,
    pub allowed_ip: IpAddr,
    pub port: Option<u16>,
    pub bind_port: Option<u16>,
}

impl Invite {
    pub fn validate(&self) -> Result<()> {
        decode_key(&self.public_key)?;
        if self.allowed_ip.is_unspecified() {
            return Err(Error::invalid("the contact address is missing"));
        }
        validate_endpoint(&self.endpoint)
    }
}

fn split_endpoint(endpoint: &str) -> Option<(&str, u16)> {
    let (host, port) = endpoint.rsplit_once(':')?;
    Some((host, port.parse().ok()?)).filter(|(host, _)| !host.is_empty())
}

pub fn endpoint_port(endpoint: &str) -> Option<u16> {
    split_endpoint(endpoint).map(|(_, port)| port)
}

pub fn validate_endpoint(endpoint: &str) -> Result<()> {
    split_endpoint(endpoint)
        .map(|_| ())
        .ok_or_else(|| Error::invalid("the endpoint must look like host:port"))
}

pub fn join_host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

impl fmt::Display for Invite {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefix = if self.allowed_ip.is_ipv4() { 32 } else { 128 };
        writeln!(formatter, "[Peer]")?;
        if !self.name.is_empty() {
            writeln!(formatter, "# Pseudo: {}", self.name)?;
        }
        if let Some(port) = self.port {
            writeln!(formatter, "# Port: {port}")?;
        }
        if let Some(port) = self.bind_port {
            writeln!(formatter, "# Bind: {port}")?;
        }
        writeln!(formatter, "PublicKey = {}", self.public_key)?;
        writeln!(formatter, "Endpoint = {}", self.endpoint)?;
        writeln!(formatter, "AllowedIPs = {}/{prefix}", self.allowed_ip)
    }
}

impl FromStr for Invite {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let mut name = None;
        let mut port = None;
        let mut bind_port = None;
        let mut fields = HashMap::new();
        for line in text.lines().map(str::trim) {
            if let Some(pseudo) = line.strip_prefix("# Pseudo:") {
                name = Some(pseudo.trim().to_string());
            } else if let Some(value) = line.strip_prefix("# Port:") {
                port = value.trim().parse().ok();
            } else if let Some(value) = line.strip_prefix("# Bind:") {
                bind_port = value.trim().parse().ok();
            } else if let Some((key, value)) = line
                .split_once('=')
                .filter(|_| !line.starts_with(['#', ';']))
            {
                fields.insert(key.trim().to_ascii_lowercase(), value.trim());
            }
        }
        let field = |key: &str| {
            fields
                .get(key)
                .copied()
                .ok_or_else(|| Error::invalid(format!("missing {key} in the configuration")))
        };
        let public_key = field("publickey")?.to_string();
        let invite = Self {
            name: name.unwrap_or_else(|| public_key.chars().take(8).collect()),
            endpoint: field("endpoint")?.to_string(),
            allowed_ip: first_address(field("allowedips")?)?,
            public_key,
            port,
            bind_port,
        };
        invite.validate()?;
        Ok(invite)
    }
}

fn first_address(allowed_ips: &str) -> Result<IpAddr> {
    allowed_ips
        .split(',')
        .filter_map(|network| network.trim().split('/').next()?.parse::<IpAddr>().ok())
        .find(|address| !address.is_unspecified())
        .ok_or_else(|| Error::invalid("AllowedIPs must contain the contact address"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "Zm9vYmFyZm9vYmFyZm9vYmFyZm9vYmFyZm9vYmFyZm8=";

    fn invite() -> Invite {
        Invite {
            name: "Alice".into(),
            public_key: KEY.into(),
            endpoint: "example.org:51820".into(),
            allowed_ip: "10.8.0.2".parse().unwrap(),
            port: Some(51820),
            bind_port: Some(51822),
        }
    }

    #[test]
    fn round_trips_through_the_configuration_format() {
        assert_eq!(invite().to_string().parse::<Invite>().unwrap(), invite());
    }

    #[test]
    fn a_configuration_without_a_bind_port_is_still_valid() {
        let text = format!("[Peer]\nPublicKey = {KEY}\nEndpoint = h:1\nAllowedIPs = 10.0.0.9/32");
        assert_eq!(text.parse::<Invite>().unwrap().bind_port, None);
    }

    #[test]
    fn keeps_the_base64_padding_of_the_key() {
        let parsed: Invite = invite().to_string().parse().unwrap();
        assert!(parsed.public_key.ends_with('='));
    }

    #[test]
    fn falls_back_to_a_name_derived_from_the_key() {
        let text = format!("[Peer]\nPublicKey = {KEY}\nEndpoint = h:1\nAllowedIPs = 10.0.0.9/32");
        assert_eq!(text.parse::<Invite>().unwrap().name, "Zm9vYmFy");
    }

    #[test]
    fn rejects_a_catch_all_allowed_ip() {
        let text = format!("PublicKey = {KEY}\nEndpoint = h:1\nAllowedIPs = 0.0.0.0/0");
        assert!(text.parse::<Invite>().is_err());
    }

    #[test]
    fn rejects_a_malformed_endpoint() {
        let text = format!("PublicKey = {KEY}\nEndpoint = nope\nAllowedIPs = 10.0.0.9/32");
        assert!(text.parse::<Invite>().is_err());
    }

    #[test]
    fn brackets_ipv6_hosts() {
        assert_eq!(join_host_port("fe80::1", 51820), "[fe80::1]:51820");
        assert_eq!(join_host_port("example.org", 51820), "example.org:51820");
    }
}
