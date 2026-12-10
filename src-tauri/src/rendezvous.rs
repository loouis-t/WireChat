use std::net::SocketAddr;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, KeyInit, Nonce};
use hkdf::Hkdf;
use onetun::config::{PublicKey, StaticSecret};
use rand::RngCore;
use sha2::Sha256;

use crate::error::{Error, Result};
use crate::profile::decode_key;

const SALT: &[u8] = b"wirechat-rendezvous";
const NONCE_LEN: usize = 12;
const COUNTER_LEN: usize = 8;

pub struct Channel {
    cipher: ChaCha20Poly1305,
    mine: String,
    theirs: String,
}

fn expand<const N: usize>(kdf: &Hkdf<Sha256>, info: &[&[u8]]) -> [u8; N] {
    let mut output = [0u8; N];
    kdf.expand_multi_info(info, &mut output)
        .expect("the output length is valid");
    output
}

fn identifier(kdf: &Hkdf<Sha256>, publisher: &PublicKey) -> String {
    expand::<16>(kdf, &[b"id", publisher.as_bytes()])
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Channel {
    pub fn between(secret: &StaticSecret, peer_key: &str) -> Result<Self> {
        let peer = PublicKey::from(decode_key(peer_key)?);
        let shared = secret.diffie_hellman(&peer);
        if !shared.was_contributory() {
            return Err(Error::invalid("unusable contact key"));
        }
        let kdf = Hkdf::<Sha256>::new(Some(SALT), shared.as_bytes());
        Ok(Self {
            cipher: ChaCha20Poly1305::new(Key::from_slice(&expand::<32>(&kdf, &[b"key"]))),
            mine: identifier(&kdf, &PublicKey::from(secret)),
            theirs: identifier(&kdf, &peer),
        })
    }

    pub fn mine(&self) -> &str {
        &self.mine
    }

    pub fn theirs(&self) -> &str {
        &self.theirs
    }

    pub fn seal(&self, counter: u64, address: SocketAddr) -> Result<String> {
        let mut nonce = [0u8; NONCE_LEN];
        rand::thread_rng().fill_bytes(&mut nonce);
        let mut message = counter.to_be_bytes().to_vec();
        message.extend_from_slice(address.to_string().as_bytes());
        let sealed = self
            .cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &message,
                    aad: self.mine.as_bytes(),
                },
            )
            .map_err(|_| Error::invalid("could not seal the rendezvous record"))?;
        Ok(STANDARD.encode([nonce.as_slice(), &sealed].concat()))
    }

    pub fn open(&self, blob: &str) -> Option<(u64, SocketAddr)> {
        let bytes = STANDARD.decode(blob).ok()?;
        let (nonce, sealed) = bytes.split_at_checked(NONCE_LEN)?;
        let message = self
            .cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad: self.theirs.as_bytes(),
                },
            )
            .ok()?;
        let (counter, address) = message.split_at_checked(COUNTER_LEN)?;
        Some((
            u64::from_be_bytes(counter.try_into().ok()?),
            std::str::from_utf8(address).ok()?.parse().ok()?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (StaticSecret, String, StaticSecret, String) {
        let first = StaticSecret::random_from_rng(rand::thread_rng());
        let second = StaticSecret::random_from_rng(rand::thread_rng());
        let key = |secret: &StaticSecret| STANDARD.encode(PublicKey::from(secret).as_bytes());
        let (first_key, second_key) = (key(&first), key(&second));
        (first, first_key, second, second_key)
    }

    #[test]
    fn a_record_only_opens_for_the_contact_it_was_made_for() {
        let (first, first_key, second, second_key) = pair();
        let address: SocketAddr = "203.0.113.9:51820".parse().unwrap();
        let from_first = Channel::between(&first, &second_key).unwrap();
        let from_second = Channel::between(&second, &first_key).unwrap();
        assert_eq!(from_first.mine(), from_second.theirs());
        assert_ne!(from_first.mine(), from_first.theirs());

        let blob = from_first.seal(42, address).unwrap();
        assert_eq!(from_second.open(&blob), Some((42, address)));
        assert_eq!(from_first.open(&blob), None);

        let (stranger, _, _, _) = pair();
        let intruder = Channel::between(&stranger, &first_key).unwrap();
        assert_eq!(intruder.open(&blob), None);
    }

    #[test]
    fn a_tampered_record_is_rejected() {
        let (first, first_key, second, second_key) = pair();
        let sender = Channel::between(&first, &second_key).unwrap();
        let receiver = Channel::between(&second, &first_key).unwrap();
        let blob = sender.seal(1, "198.51.100.1:1".parse().unwrap()).unwrap();
        let mut bytes = STANDARD.decode(&blob).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        assert_eq!(receiver.open(&STANDARD.encode(bytes)), None);
        assert_eq!(receiver.open("not base64"), None);
    }
}
