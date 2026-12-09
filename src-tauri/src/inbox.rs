use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tokio::sync::broadcast;

use crate::db::{self, Message};
use crate::error::{Error, Result};

const MAX_BODY: usize = 64 * 1024;
const MAX_UID: usize = 64;

#[derive(Deserialize, Serialize)]
pub struct Packet {
    pub uid: String,
    pub content: String,
}

#[derive(Clone)]
pub struct Inbox {
    pub db: SqlitePool,
    pub peer_key: String,
    pub events: broadcast::Sender<Message>,
}

impl Inbox {
    pub fn router(self) -> Router {
        Router::new()
            .route("/receive", post(receive))
            .layer(DefaultBodyLimit::max(MAX_BODY))
            .with_state(self)
    }

    async fn accept(&self, packet: &Packet) -> Result<()> {
        let content = db::clean_content(&packet.content)?;
        if packet.uid.is_empty() || packet.uid.len() > MAX_UID {
            return Err(Error::invalid("invalid message id"));
        }
        if let Some(message) =
            db::insert_incoming(&self.db, &self.peer_key, content, &packet.uid).await?
        {
            let _ = self.events.send(message);
        }
        Ok(())
    }
}

async fn receive(State(inbox): State<Inbox>, Json(packet): Json<Packet>) -> StatusCode {
    match inbox.accept(&packet).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(Error::Invalid(_)) => StatusCode::BAD_REQUEST,
        Err(error) => {
            log::error!("could not store a received message: {error}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}
