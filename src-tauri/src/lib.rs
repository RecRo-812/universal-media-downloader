pub mod commands;
pub mod components;
pub mod error;
pub mod history;
pub mod paths;
pub mod process;
pub mod queue;
pub mod settings;
pub mod ytdlp_cmd;

use crate::commands::AppState;
use crate::history::{HistoryEntry, HistoryStore};
use crate::paths::AppPaths;
use crate::queue::{DownloadQueueManager, JobStatus, QueueEvent};
use crate::settings::SettingsStore;
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            let paths = AppPaths::resolve()?;
            paths.ensure_dirs()?;

            let initial_settings = SettingsStore::load(&paths)?;
            let history = HistoryStore::open(&paths.history_db())?;

            let app_handle = app.handle().clone();
            let history_for_cb = history.clone();

            let event_cb = Arc::new(move |event: QueueEvent| match event {
                QueueEvent::Progress(prog) => {
                    let _ = app_handle.emit("download://progress", &prog);
                }
                QueueEvent::JobUpdated(snap) => {
                    if matches!(snap.status, JobStatus::Completed | JobStatus::Failed) {
                        let entry = HistoryEntry::from_snapshot(&snap);
                        let _ = history_for_cb.insert_or_update(&entry);
                    }
                    let _ = app_handle.emit("download://updated", &snap);
                }
            });

            let queue = Arc::new(DownloadQueueManager::new(
                paths.clone(),
                initial_settings.clone(),
                event_cb,
            ));

            app.manage(AppState {
                paths,
                settings: Arc::new(RwLock::new(initial_settings)),
                queue,
                history,
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_state,
            commands::inspect_components,
            commands::install_components,
            commands::import_system_components,
            commands::save_settings,
            commands::test_network,
            commands::import_cookies_file,
            commands::probe_url,
            commands::enqueue_download,
            commands::cancel_download,
            commands::retry_download,
            commands::list_queue,
            commands::query_history,
            commands::list_history_extractors,
            commands::delete_history_entry,
            commands::clear_history,
            commands::open_downloaded_file,
            commands::reveal_in_folder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
