use std::sync::Arc;

use tauri::State;

use crate::db::{Conversation, Message, Peer};
use crate::engine::Engine;
use crate::error::Result;
use crate::invite::Invite;
use crate::profile::{Profile, ProfileView};

type Shared<'a> = State<'a, Arc<Engine>>;

#[tauri::command]
pub async fn profile(engine: Shared<'_>) -> Result<ProfileView> {
    engine.profile().await
}

#[tauri::command]
pub async fn update_profile(engine: Shared<'_>, profile: Profile) -> Result<ProfileView> {
    engine.update_profile(profile).await
}

#[tauri::command]
pub async fn regenerate_identity(engine: Shared<'_>) -> Result<ProfileView> {
    engine.regenerate_identity().await
}

#[tauri::command]
pub async fn detect_public_host(engine: Shared<'_>) -> Result<String> {
    engine.detect_public_host().await
}

#[tauri::command]
pub async fn conversations(engine: Shared<'_>) -> Result<Vec<Conversation>> {
    engine.conversations().await
}

#[tauri::command]
pub async fn messages(engine: Shared<'_>, peer_key: String) -> Result<Vec<Message>> {
    engine.messages(&peer_key).await
}

#[tauri::command]
pub async fn send_message(
    engine: Shared<'_>,
    peer_key: String,
    content: String,
) -> Result<Message> {
    engine.send(&peer_key, &content).await
}

#[tauri::command]
pub async fn add_peer(engine: Shared<'_>, invite: Invite) -> Result<Peer> {
    engine.add_peer(invite).await
}

#[tauri::command]
pub async fn remove_peer(engine: Shared<'_>, peer_key: String) -> Result<()> {
    engine.remove_peer(&peer_key).await
}

#[tauri::command]
pub async fn set_endpoint(engine: Shared<'_>, peer_key: String, endpoint: String) -> Result<Peer> {
    engine.set_endpoint(&peer_key, &endpoint).await
}

#[tauri::command]
pub async fn refresh_endpoint(engine: Shared<'_>, peer_key: String) -> Result<Peer> {
    engine.refresh_endpoint(&peer_key).await
}

#[tauri::command]
pub async fn my_invite(engine: Shared<'_>, peer_key: Option<String>) -> Result<String> {
    engine.my_invite(peer_key.as_deref()).await
}

#[tauri::command]
pub fn parse_invite(text: String) -> Result<Invite> {
    text.parse()
}
