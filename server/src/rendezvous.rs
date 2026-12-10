use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Extension};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

const TTL: Duration = Duration::from_secs(300);
const MAX_ENTRIES: usize = 100_000;
const MAX_BATCH: usize = 128;
const MAX_BLOB: usize = 512;
const ID_LEN: usize = 32;
const MAX_EXCHANGE: usize = 96 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Entry {
    pub id: String,
    pub blob: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Exchange {
    #[serde(default)]
    pub publish: Vec<Entry>,
    #[serde(default)]
    pub fetch: Vec<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Found {
    pub found: Vec<Entry>,
}

#[derive(Default)]
pub struct Store {
    entries: Mutex<HashMap<String, (Instant, String)>>,
}

fn acceptable(entry: &Entry) -> bool {
    entry.id.len() == ID_LEN
        && entry
            .id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        && entry.blob.len() <= MAX_BLOB
}

impl Store {
    pub fn exchange(&self, exchange: Exchange) -> Option<Found> {
        if exchange.publish.len() > MAX_BATCH || exchange.fetch.len() > MAX_BATCH {
            return None;
        }
        let now = Instant::now();
        let mut entries = self.entries.lock().unwrap();
        for entry in exchange.publish.into_iter().filter(acceptable) {
            if entries.len() >= MAX_ENTRIES
                && !entries.contains_key(&entry.id)
                && let Some(evicted) = entries.keys().next().cloned()
            {
                entries.remove(&evicted);
            }
            entries.insert(entry.id, (now, entry.blob));
        }
        let found = exchange
            .fetch
            .into_iter()
            .filter_map(|id| {
                let (stored_at, blob) = entries.get(&id)?;
                (now.duration_since(*stored_at) < TTL).then(|| Entry {
                    blob: blob.clone(),
                    id,
                })
            })
            .collect();
        Some(Found { found })
    }

    pub fn prune(&self) {
        let now = Instant::now();
        self.entries
            .lock()
            .unwrap()
            .retain(|_, (stored_at, _)| now.duration_since(*stored_at) < TTL);
    }
}

async fn exchange(
    Extension(store): Extension<Arc<Store>>,
    Json(exchange): Json<Exchange>,
) -> Result<Json<Found>, StatusCode> {
    store
        .exchange(exchange)
        .map(Json)
        .ok_or(StatusCode::BAD_REQUEST)
}

pub fn routes<S: Clone + Send + Sync + 'static>(store: Arc<Store>) -> Router<S> {
    Router::new()
        .route(
            "/rendezvous",
            post(exchange).layer(DefaultBodyLimit::max(MAX_EXCHANGE)),
        )
        .layer(Extension(store))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: char, blob: &str) -> Entry {
        Entry {
            id: id.to_string().repeat(ID_LEN),
            blob: blob.to_string(),
        }
    }

    fn fetch(store: &Store, id: char) -> Vec<String> {
        let found = store
            .exchange(Exchange {
                publish: vec![],
                fetch: vec![id.to_string().repeat(ID_LEN)],
            })
            .unwrap();
        found.found.into_iter().map(|entry| entry.blob).collect()
    }

    #[test]
    fn a_published_record_is_returned_and_replaced() {
        let store = Store::default();
        let publish = |blob| Exchange {
            publish: vec![entry('a', blob)],
            fetch: vec![],
        };
        store.exchange(publish("first")).unwrap();
        assert_eq!(fetch(&store, 'a'), ["first"]);
        store.exchange(publish("second")).unwrap();
        assert_eq!(fetch(&store, 'a'), ["second"]);
        assert!(fetch(&store, 'b').is_empty());
    }

    #[test]
    fn malformed_records_are_ignored_and_batches_are_capped() {
        let store = Store::default();
        let bad_id = Entry {
            id: "short".into(),
            blob: "x".into(),
        };
        let too_big = entry('c', &"x".repeat(MAX_BLOB + 1));
        store
            .exchange(Exchange {
                publish: vec![bad_id, too_big],
                fetch: vec![],
            })
            .unwrap();
        assert!(fetch(&store, 'c').is_empty());
        let batch = Exchange {
            publish: vec![],
            fetch: vec!["a".repeat(ID_LEN); MAX_BATCH + 1],
        };
        assert!(store.exchange(batch).is_none());
    }

    #[test]
    fn records_expire() {
        let store = Store::default();
        store
            .exchange(Exchange {
                publish: vec![entry('d', "x")],
                fetch: vec![],
            })
            .unwrap();
        store
            .entries
            .lock()
            .unwrap()
            .values_mut()
            .for_each(|(stored_at, _)| *stored_at -= TTL);
        assert!(fetch(&store, 'd').is_empty());
        store.prune();
        assert!(store.entries.lock().unwrap().is_empty());
    }
}
