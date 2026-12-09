use std::time::Duration;

use reqwest::Client;
use sqlx::SqlitePool;
use tokio::sync::{broadcast, mpsc};
use tokio::time::sleep;

use crate::db::{self, Message};
use crate::error::Result;
use crate::inbox::Packet;

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LONGEST_RETRY: Duration = Duration::from_secs(30);

pub struct Courier {
    pub db: SqlitePool,
    pub events: broadcast::Sender<Message>,
    pub http: Client,
}

impl Courier {
    pub async fn run(self, port: u16, mut queue: mpsc::UnboundedReceiver<Message>) {
        while let Some(message) = queue.recv().await {
            let mut wait = FIRST_RETRY;
            while let Err(error) = self.deliver(port, &message).await {
                log::warn!(
                    "message {} was not delivered, retrying in {wait:?}: {error}",
                    message.id
                );
                sleep(wait).await;
                wait = (wait * 2).min(LONGEST_RETRY);
            }
        }
    }

    async fn deliver(&self, port: u16, message: &Message) -> Result<()> {
        self.http
            .post(format!("http://127.0.0.1:{port}/receive"))
            .json(&Packet {
                uid: message.uid.clone(),
                content: message.content.clone(),
            })
            .send()
            .await?
            .error_for_status()?;
        let delivered = db::mark_delivered(&self.db, message.id).await?;
        let _ = self.events.send(delivered);
        Ok(())
    }
}
