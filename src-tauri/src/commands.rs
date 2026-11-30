use crate::components::{
    check_network_connectivity, import_system_components as import_pc_components,
    install_or_update_components, EngineKind, EngineStatus, NetworkDiagnosticsResult,
};
use crate::error::{classify_ytdlp_stderr, AppError, ErrorCode};
use crate::history::{HistoryEntry, HistoryQuery, HistoryStore};
use crate::paths::AppPaths;
use crate::process::spawn_hidden_process;
use crate::queue::{DownloadQueueManager, EnqueueRequest, QueueJobSnapshot};
use crate::settings::{
    validate_netscape_cookies, validate_proxy_url, AppSettings, SettingsStore,
};
use crate::ytdlp_cmd::{
    build_probe_args, parse_probe_json, validate_http_url, VideoProbeResult,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tokio::io::AsyncReadExt;
use tokio::sync::RwLock;

pub struct AppState {
    pub paths: AppPaths,
    pub settings: Arc<RwLock<AppSettings>>,
    pub queue: Arc<DownloadQueueManager>,
    pub history: HistoryStore,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapPathsInfo {
    pub bin_dir: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapState {
    pub settings: AppSettings,
    pub components: Vec<EngineStatus>,
    pub queue: Vec<QueueJobSnapshot>,
    pub cookies_file_present: bool,
    pub paths: BootstrapPathsInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookiesImportResult {
    pub cookies_file_present: bool,
    pub message: String,
}

async fn ensure_all_engines_ready(paths: &AppPaths) -> Result<(), AppError> {
    let statuses = crate::components::inspect_components(paths).await;
    let missing: Vec<&str> = statuses
        .iter()
        .filter(|s| !s.installed || !s.valid)
        .map(|s| s.kind.display_name())
        .collect();

    if !missing.is_empty() {
        return Err(AppError::new(
            ErrorCode::MissingComponents,
            format!(
                "Не установлены или повреждены необходимые компоненты: {}",
                missing.join(", ")
            ),
        )
        .with_hint("Откройте «Компоненты» или мастер настройки и установите недостающие движки"));
    }
    Ok(())
}

#[tauri::command]
pub async fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapState, AppError> {
    let settings = state.settings.read().await.clone();
    let components = crate::components::inspect_components(&state.paths).await;
    let queue = state.queue.list_jobs().await;
    let cookies_file_present = state.paths.imported_cookies_file().is_file();

    Ok(BootstrapState {
        settings,
        components,
        queue,
        cookies_file_present,
        paths: BootstrapPathsInfo {
            bin_dir: state.paths.bin_dir.clone(),
            data_dir: state.paths.data_dir.clone(),
            log_dir: state.paths.log_dir.clone(),
        },
    })
}

#[tauri::command]
pub async fn inspect_components(state: State<'_, AppState>) -> Result<Vec<EngineStatus>, AppError> {
    Ok(crate::components::inspect_components(&state.paths).await)
}

#[tauri::command]
pub async fn install_components(
    app: AppHandle,
    state: State<'_, AppState>,
    targets: Vec<EngineKind>,
) -> Result<Vec<EngineStatus>, AppError> {
    if state.queue.active_count().await > 0 {
        return Err(AppError::new(
            ErrorCode::ActiveDownloads,
            "Нельзя устанавливать или обновлять компоненты во время активных загрузок",
        )
        .with_hint("Дождитесь завершения загрузок или отмените их на вкладке «Загрузчик»"));
    }

    let proxy = state
        .settings
        .read()
        .await
        .effective_proxy()
        .map(ToString::to_string);

    install_or_update_components(&state.paths, proxy.as_deref(), targets, move |ev| {
        let _ = app.emit("components://progress", &ev);
    })
    .await
}

#[tauri::command]
pub async fn import_system_components(
    state: State<'_, AppState>,
    targets: Vec<EngineKind>,
) -> Result<Vec<EngineStatus>, AppError> {
    if state.queue.active_count().await > 0 {
        return Err(AppError::new(
            ErrorCode::ActiveDownloads,
            "Нельзя заменять компоненты во время активных загрузок",
        )
        .with_hint("Дождитесь завершения загрузок или отмените их на вкладке «Загрузчик»"));
    }

    import_pc_components(&state.paths, targets).await
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, AppError> {
    SettingsStore::save(&state.paths, &settings)?;
    let reloaded = SettingsStore::load(&state.paths)?;
    {
        let mut guard = state.settings.write().await;
        *guard = reloaded.clone();
    }
    state.queue.update_settings(reloaded.clone()).await;
    Ok(reloaded)
}

#[tauri::command]
pub async fn test_network(
    proxy_url: Option<String>,
) -> Result<NetworkDiagnosticsResult, AppError> {
    let validated_proxy = match proxy_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(validate_proxy_url(raw)?),
        None => None,
    };

    Ok(check_network_connectivity(validated_proxy.as_deref()).await)
}

#[tauri::command]
pub async fn import_cookies_file(
    state: State<'_, AppState>,
    source_path: Option<String>,
    raw_content: Option<String>,
) -> Result<CookiesImportResult, AppError> {
    let content = match (source_path, raw_content) {
        (_, Some(text)) if !text.trim().is_empty() => text,
        (Some(path), _) => fs::read_to_string(&path).map_err(|err| {
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось прочитать выбранный файл cookies.txt",
            )
            .with_detail(err.to_string())
        })?,
        _ => {
            return Err(AppError::new(
                ErrorCode::InvalidSettings,
                "Не передан файл cookies.txt",
            ));
        }
    };

    validate_netscape_cookies(&content)?;
    state.paths.ensure_dirs()?;

    let dest = state.paths.imported_cookies_file();
    let tmp = dest.with_extension("txt.tmp");
    fs::write(&tmp, content.as_bytes()).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        AppError::new(ErrorCode::DiskError, "Не удалось записать файл cookies.txt")
            .with_detail(err.to_string())
    })?;
    fs::rename(&tmp, &dest).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        AppError::new(ErrorCode::DiskError, "Не удалось сохранить файл cookies.txt")
            .with_detail(err.to_string())
    })?;

    Ok(CookiesImportResult {
        cookies_file_present: true,
        message: "Файл cookies.txt проверен и сохранён".to_string(),
    })
}

#[tauri::command]
pub async fn probe_url(
    state: State<'_, AppState>,
    url: String,
) -> Result<VideoProbeResult, AppError> {
    let safe_url = validate_http_url(&url)?;
    ensure_all_engines_ready(&state.paths).await?;

    let settings = state.settings.read().await.clone();
    let args = build_probe_args(&state.paths, &settings, &safe_url);
    let mut proc = spawn_hidden_process(&state.paths.ytdlp_exe(), &args)?;

    let mut stdout_stream = proc.take_stdout();
    let mut stderr_stream = proc.take_stderr();

    let stdout_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut out) = stdout_stream {
            let _ = out.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut err) = stderr_stream {
            let _ = err.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let wait_res = tokio::time::timeout(std::time::Duration::from_secs(45), proc.wait()).await;
    let status = match wait_res {
        Ok(res) => res?,
        Err(_) => {
            proc.kill_tree().await;
            return Err(AppError::new(
                ErrorCode::NetworkTls,
                "Превышено время ожидания ответа от сайта (45 сек.)",
            )
            .with_hint("Проверьте соединение или включите прокси в настройках"));
        }
    };

    let stdout_text = stdout_task.await.unwrap_or_default();
    let stderr_text = stderr_task.await.unwrap_or_default();

    if status.success() {
        return parse_probe_json(&stdout_text, &safe_url);
    }

    if !stdout_text.trim().is_empty() {
        if let Err(err) = parse_probe_json(&stdout_text, &safe_url) {
            if matches!(
                err.code,
                ErrorCode::PlaylistUnsupported | ErrorCode::LiveStream
            ) {
                return Err(err);
            }
        }
    }

    Err(classify_ytdlp_stderr(&stderr_text))
}

#[tauri::command]
pub async fn enqueue_download(
    state: State<'_, AppState>,
    req: EnqueueRequest,
) -> Result<QueueJobSnapshot, AppError> {
    ensure_all_engines_ready(&state.paths).await?;
    state.queue.enqueue(req).await
}

#[tauri::command]
pub async fn cancel_download(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<QueueJobSnapshot, AppError> {
    state.queue.cancel(&job_id).await
}

#[tauri::command]
pub async fn retry_download(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<QueueJobSnapshot, AppError> {
    ensure_all_engines_ready(&state.paths).await?;
    state.queue.retry(&job_id).await
}

#[tauri::command]
pub async fn list_queue(state: State<'_, AppState>) -> Result<Vec<QueueJobSnapshot>, AppError> {
    Ok(state.queue.list_jobs().await)
}

#[tauri::command]
pub async fn query_history(
    state: State<'_, AppState>,
    query: HistoryQuery,
) -> Result<Vec<HistoryEntry>, AppError> {
    state.history.query(&query)
}

#[tauri::command]
pub async fn list_history_extractors(
    state: State<'_, AppState>,
) -> Result<Vec<String>, AppError> {
    state.history.list_extractors()
}

#[tauri::command]
pub async fn delete_history_entry(
    state: State<'_, AppState>,
    id: String,
    delete_file: bool,
) -> Result<(), AppError> {
    state.history.delete_entry(&id, delete_file)
}

#[tauri::command]
pub async fn clear_history(
    state: State<'_, AppState>,
    delete_files: bool,
) -> Result<(), AppError> {
    state.history.clear(delete_files)
}

#[tauri::command]
pub async fn open_downloaded_file(app: AppHandle, path: String) -> Result<(), AppError> {
    let target = PathBuf::from(&path);
    if !target.is_file() {
        return Err(AppError::new(
            ErrorCode::DiskError,
            "Файл перемещён или удалён с диска",
        ));
    }

    app.opener()
        .open_path(&path, None::<&str>)
        .map_err(|err| {
            AppError::new(ErrorCode::DiskError, "Не удалось открыть файл")
                .with_detail(err.to_string())
        })
}

#[tauri::command]
pub async fn reveal_in_folder(app: AppHandle, path: String) -> Result<(), AppError> {
    let target = PathBuf::from(&path);
    if target.exists() {
        app.opener().reveal_item_in_dir(&target).map_err(|err| {
            AppError::new(ErrorCode::DiskError, "Не удалось показать файл в Проводнике")
                .with_detail(err.to_string())
        })
    } else if let Some(parent) = target.parent().filter(|p| p.exists()) {
        app.opener()
            .open_path(parent.to_string_lossy().as_ref(), None::<&str>)
            .map_err(|err| {
                AppError::new(ErrorCode::DiskError, "Не удалось открыть папку")
                    .with_detail(err.to_string())
            })
    } else {
        Err(AppError::new(
            ErrorCode::DiskError,
            "Папка или файл больше не существуют на диске",
        ))
    }
}
