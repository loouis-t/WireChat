use std::path::Path;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{FromRow, SqlitePool};

use crate::error::{Error, Result};

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct Peer {
    pub public_key: String,
    pub name: String,
    pub endpoint: String,
    pub allowed_ip: String,
    pub listen_port: u16,
    #[serde(skip)]
    pub their_port: Option<u16>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct Message {
    pub id: i64,
    pub peer_key: String,
    pub outgoing: bool,
    pub content: String,
    pub timestamp: DateTime<Utc>,
    pub delivered: bool,
    #[serde(skip)]
    pub uid: String,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct Conversation {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub peer: Peer,
    pub last_message: Option<String>,
    pub last_at: Option<DateTime<Utc>>,
}

pub async fn connect(path: &Path) -> Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .synchronous(SqliteSynchronous::Normal);
    let pool = SqlitePoolOptions::new().connect_with(options).await?;
    sqlx::migrate!().run(&pool).await?;
    Ok(pool)
}

pub fn clean_content(content: &str) -> Result<&str> {
    Some(content.trim())
        .filter(|content| !content.is_empty())
        .ok_or_else(|| Error::invalid("empty message"))
}

pub async fn peers(pool: &SqlitePool) -> Result<Vec<Peer>> {
    Ok(sqlx::query_as("SELECT * FROM peers ORDER BY name")
        .fetch_all(pool)
        .await?)
}

pub async fn peer(pool: &SqlitePool, public_key: &str) -> Result<Peer> {
    sqlx::query_as("SELECT * FROM peers WHERE public_key = ?")
        .bind(public_key)
        .fetch_optional(pool)
        .await?
        .ok_or(Error::UnknownPeer)
}

pub async fn conversations(pool: &SqlitePool) -> Result<Vec<Conversation>> {
    Ok(sqlx::query_as(
        "SELECT p.*, m.content AS last_message, m.timestamp AS last_at
         FROM peers p
         LEFT JOIN messages m
           ON m.id = (SELECT MAX(id) FROM messages WHERE peer_key = p.public_key)
         ORDER BY m.id IS NULL, m.id DESC, p.name",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn insert_peer(pool: &SqlitePool, peer: &Peer) -> Result<()> {
    sqlx::query(
        "INSERT INTO peers (public_key, name, endpoint, allowed_ip, listen_port, their_port)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&peer.public_key)
    .bind(&peer.name)
    .bind(&peer.endpoint)
    .bind(&peer.allowed_ip)
    .bind(peer.listen_port)
    .bind(peer.their_port)
    .execute(pool)
    .await
    .map_err(|error| match error {
        sqlx::Error::Database(database) if database.is_unique_violation() => Error::DuplicatePeer,
        other => other.into(),
    })?;
    Ok(())
}

pub async fn update_endpoint(pool: &SqlitePool, public_key: &str, endpoint: &str) -> Result<Peer> {
    sqlx::query_as("UPDATE peers SET endpoint = ? WHERE public_key = ? RETURNING *")
        .bind(endpoint)
        .bind(public_key)
        .fetch_optional(pool)
        .await?
        .ok_or(Error::UnknownPeer)
}

pub async fn delete_peer(pool: &SqlitePool, public_key: &str) -> Result<()> {
    let deleted = sqlx::query("DELETE FROM peers WHERE public_key = ?")
        .bind(public_key)
        .execute(pool)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(Error::UnknownPeer);
    }
    Ok(())
}

pub async fn next_listen_port(pool: &SqlitePool, base: u16) -> Result<u16> {
    let highest: Option<u16> = sqlx::query_scalar("SELECT MAX(listen_port) FROM peers")
        .fetch_one(pool)
        .await?;
    highest
        .map_or(Some(base), |port| port.checked_add(1))
        .map(|port| port.max(base))
        .ok_or_else(|| Error::invalid("no listening port left"))
}

pub async fn port_in_use(pool: &SqlitePool, port: u16) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM peers WHERE listen_port = ?)")
            .bind(port)
            .fetch_one(pool)
            .await?,
    )
}

pub async fn messages(pool: &SqlitePool, peer_key: &str) -> Result<Vec<Message>> {
    Ok(
        sqlx::query_as("SELECT * FROM messages WHERE peer_key = ? ORDER BY id")
            .bind(peer_key)
            .fetch_all(pool)
            .await?,
    )
}

pub async fn undelivered(pool: &SqlitePool, peer_key: &str) -> Result<Vec<Message>> {
    Ok(sqlx::query_as(
        "SELECT * FROM messages WHERE peer_key = ? AND outgoing AND NOT delivered ORDER BY id",
    )
    .bind(peer_key)
    .fetch_all(pool)
    .await?)
}

async fn insert_message(
    pool: &SqlitePool,
    peer_key: &str,
    outgoing: bool,
    content: &str,
    uid: &str,
) -> Result<Option<Message>> {
    Ok(sqlx::query_as(
        "INSERT INTO messages (peer_key, outgoing, content, timestamp, delivered, uid)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (peer_key, uid) DO NOTHING
         RETURNING *",
    )
    .bind(peer_key)
    .bind(outgoing)
    .bind(content)
    .bind(Utc::now())
    .bind(!outgoing)
    .bind(uid)
    .fetch_optional(pool)
    .await?)
}

pub async fn insert_outgoing(pool: &SqlitePool, peer_key: &str, content: &str) -> Result<Message> {
    let uid = format!("{:032x}", rand::random::<u128>());
    insert_message(pool, peer_key, true, content, &uid)
        .await?
        .ok_or_else(|| Error::invalid("duplicate message"))
}

pub async fn insert_incoming(
    pool: &SqlitePool,
    peer_key: &str,
    content: &str,
    uid: &str,
) -> Result<Option<Message>> {
    insert_message(pool, peer_key, false, content, uid).await
}

pub async fn mark_delivered(pool: &SqlitePool, id: i64) -> Result<Message> {
    Ok(
        sqlx::query_as("UPDATE messages SET delivered = 1 WHERE id = ? RETURNING *")
            .bind(id)
            .fetch_one(pool)
            .await?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool_with_peer() -> (tempfile::TempDir, SqlitePool) {
        let dir = tempfile::TempDir::new().unwrap();
        let pool = connect(&dir.path().join("test.sqlite")).await.unwrap();
        let peer = Peer {
            public_key: "key".into(),
            name: "Bob".into(),
            endpoint: "h:1".into(),
            allowed_ip: "10.0.0.2".into(),
            listen_port: 51820,
            their_port: None,
        };
        insert_peer(&pool, &peer).await.unwrap();
        (dir, pool)
    }

    #[tokio::test]
    async fn a_message_received_twice_is_stored_once() {
        let (_dir, pool) = pool_with_peer().await;
        assert!(
            insert_incoming(&pool, "key", "hello", "abc")
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            insert_incoming(&pool, "key", "hello", "abc")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            insert_incoming(&pool, "key", "hello", "def")
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(messages(&pool, "key").await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn listen_ports_are_reported_as_in_use() {
        let (_dir, pool) = pool_with_peer().await;
        assert!(port_in_use(&pool, 51820).await.unwrap());
        assert!(!port_in_use(&pool, 51821).await.unwrap());
    }
}
