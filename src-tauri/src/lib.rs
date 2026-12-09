mod address;
mod commands;
mod coordinator;
mod courier;
mod db;
mod engine;
mod error;
mod inbox;
mod invite;
mod profile;
mod tunnel;

pub use db::Message;
pub use engine::Engine;
pub use error::Error;
pub use invite::Invite;
pub use profile::Profile;

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast::{self, error::RecvError};

const MESSAGE_EVENT: &str = "message";

async fn forward_events(app: AppHandle, mut events: broadcast::Receiver<Message>) {
    loop {
        match events.recv().await {
            Ok(message) => {
                if let Err(error) = app.emit(MESSAGE_EVENT, message) {
                    log::error!("could not notify the window: {error}");
                }
            }
            Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => break,
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::init();
    tauri::Builder::default()
        .setup(|app| {
            let engine = tauri::async_runtime::block_on(Engine::open(&app.path().app_data_dir()?))?;
            tauri::async_runtime::spawn(forward_events(app.handle().clone(), engine.subscribe()));
            app.manage(engine);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::profile,
            commands::update_profile,
            commands::regenerate_identity,
            commands::detect_public_host,
            commands::conversations,
            commands::messages,
            commands::send_message,
            commands::add_peer,
            commands::remove_peer,
            commands::set_endpoint,
            commands::refresh_endpoint,
            commands::my_invite,
            commands::parse_invite,
        ])
        .run(tauri::generate_context!())
        .expect("error while running WireChat");
}
