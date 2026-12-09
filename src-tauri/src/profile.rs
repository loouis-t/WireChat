use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};
use onetun::config::{PublicKey, StaticSecret};
use rand::Rng;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::error::{Error, Result};

const DEFAULT_BASE_PORT: u16 = 51820;

fn random_interface_ip() -> IpAddr {
    let mut rng = rand::thread_rng();
    Ipv4Addr::new(
        10,
        rng.gen_range(0..=255),
        rng.gen_range(0..=255),
        rng.gen_range(1..=254),
    )
    .into()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Profile {
    pub display_name: String,
    pub interface_ip: IpAddr,
    pub public_host: String,
    pub base_port: u16,
    pub coordinator_url: String,
    pub stun_server: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            display_name: String::new(),
            interface_ip: random_interface_ip(),
            public_host: String::new(),
            base_port: DEFAULT_BASE_PORT,
            coordinator_url: String::new(),
            stun_server: String::new(),
        }
    }
}

impl Profile {
    pub fn coordinator(&self) -> Option<Url> {
        let address = self.coordinator_url.trim();
        let address = match address {
            "" => return None,
            address if address.contains("://") => address.to_string(),
            address => format!("https://{address}"),
        };
        Url::parse(&address).ok()
    }
}

#[derive(Deserialize, Serialize)]
pub struct Stored {
    private_key: String,
    #[serde(flatten)]
    pub profile: Profile,
}

#[derive(Clone, Serialize)]
pub struct ProfileView {
    #[serde(flatten)]
    pub profile: Profile,
    pub public_key: String,
}

pub fn decode_key(key: &str) -> Result<[u8; 32]> {
    STANDARD
        .decode(key.trim())
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| Error::invalid("invalid WireGuard key"))
}

impl Stored {
    pub fn secret(&self) -> Result<StaticSecret> {
        Ok(StaticSecret::from(decode_key(&self.private_key)?))
    }

    pub fn public_key(&self) -> Result<String> {
        let public = PublicKey::from(&self.secret()?);
        Ok(STANDARD.encode(public.as_bytes()))
    }

    pub fn regenerate(&mut self) {
        self.private_key = random_key();
        self.profile.interface_ip = random_interface_ip();
    }

    pub fn view(&self) -> Result<ProfileView> {
        Ok(ProfileView {
            profile: self.profile.clone(),
            public_key: self.public_key()?,
        })
    }

    pub async fn load_or_create(dir: &Path) -> Result<Self> {
        let stored = match tokio::fs::read(file(dir)).await {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self {
                private_key: random_key(),
                profile: Profile::default(),
            },
            Err(error) => return Err(error.into()),
        };
        stored.save(dir).await?;
        Ok(stored)
    }

    pub async fn save(&self, dir: &Path) -> Result<()> {
        let path = file(dir);
        let temporary = path.with_extension("tmp");
        let _ = tokio::fs::remove_file(&temporary).await;
        let mut file = private_file().open(&temporary).await?;
        file.write_all(&serde_json::to_vec_pretty(self)?).await?;
        file.flush().await?;
        drop(file);
        tokio::fs::rename(&temporary, &path).await?;
        Ok(())
    }
}

impl Profile {
    pub fn validate(&self) -> Result<()> {
        if self.base_port < 1024 {
            return Err(Error::invalid("the base port must be 1024 or higher"));
        }
        if self.interface_ip.is_unspecified() || self.interface_ip.is_multicast() {
            return Err(Error::invalid("invalid WireGuard address"));
        }
        Ok(())
    }
}

fn random_key() -> String {
    STANDARD.encode(rand::random::<[u8; 32]>())
}

fn file(dir: &Path) -> PathBuf {
    dir.join("profile.json")
}

fn private_file() -> tokio::fs::OpenOptions {
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    options
}

#[cfg(test)]
mod tests {
    use super::Profile;

    fn host_of(address: &str) -> Option<String> {
        let profile = Profile {
            coordinator_url: address.to_string(),
            ..Profile::default()
        };
        profile
            .coordinator()
            .map(|url| format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default()))
    }

    #[test]
    fn coordinator_defaults_to_https() {
        assert_eq!(
            host_of("wirechat.example.org").as_deref(),
            Some("https://wirechat.example.org")
        );
        assert_eq!(
            host_of(" http://10.0.0.1:49369/ ").as_deref(),
            Some("http://10.0.0.1")
        );
        assert_eq!(host_of("  "), None);
    }
}
