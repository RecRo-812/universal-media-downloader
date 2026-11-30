use crate::error::{classify_ytdlp_stderr, AppError, ErrorCode};
use crate::paths::AppPaths;
use crate::process::{spawn_hidden_process, ProcessKillHandle};
use crate::settings::AppSettings;
use crate::ytdlp_cmd::{
    build_download_args, format_clip_display_range, validate_clip_range, validate_http_url,
    DownloadJobSpec, OutputMode,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Downloading,
    Postprocessing,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            JobStatus::Queued | JobStatus::Downloading | JobStatus::Postprocessing
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressUpdate {
    pub job_id: String,
    pub status: JobStatus,
    pub percent: f32,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<f64>,
    pub eta_sec: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ParsedProgressLine {
    Download {
        percent: Option<f32>,
        downloaded_bytes: Option<u64>,
        total_bytes: Option<u64>,
        speed_bps: Option<f64>,
        eta_sec: Option<u64>,
    },
    Postprocess {
        status: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueJobSnapshot {
    pub id: String,
    pub url: String,
    pub title: String,
    pub extractor: String,
    pub thumbnail_url: Option<String>,
    pub mode: OutputMode,
    pub quality_label: String,
    pub clip_range: Option<String>,
    pub duration_sec: Option<u64>,
    pub output_dir: PathBuf,
    pub status: JobStatus,
    pub percent: f32,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<f64>,
    pub eta_sec: Option<u64>,
    pub file_path: Option<PathBuf>,
    pub file_size_bytes: Option<u64>,
    pub error: Option<AppError>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub spec: DownloadJobSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnqueueRequest {
    pub title: String,
    pub extractor: String,
    pub thumbnail_url: Option<String>,
    pub quality_label: String,
    pub duration_sec: Option<u64>,
    pub spec: DownloadJobSpec,
}

#[derive(Debug, Clone)]
pub enum QueueEvent {
    Progress(ProgressUpdate),
    JobUpdated(QueueJobSnapshot),
}

pub enum JobExecutionOutcome {
    Completed {
        file_path: Option<PathBuf>,
        file_size_bytes: Option<u64>,
    },
    Failed(AppError),
    Cancelled,
}

pub struct JobExecutionContext {
    pub job_id: String,
    pub paths: AppPaths,
    pub settings: AppSettings,
    pub spec: DownloadJobSpec,
    pub cancel_flag: Arc<AtomicBool>,
    pub kill_slot: Arc<StdMutex<Option<ProcessKillHandle>>>,
    pub on_progress: Arc<dyn Fn(ParsedProgressLine) + Send + Sync>,
}

pub type RunnerFuture = Pin<Box<dyn Future<Output = JobExecutionOutcome> + Send>>;
pub type JobRunner = Arc<dyn Fn(JobExecutionContext) -> RunnerFuture + Send + Sync>;

pub fn parse_ytdlp_progress_line(line: &str) -> Option<ParsedProgressLine> {
    let trimmed = line.trim();

    if let Some(json_str) = trimmed
        .strip_prefix("DL_PROG:")
        .or_else(|| trimmed.strip_prefix("download:"))
    {
        let v: Value = serde_json::from_str(json_str.trim()).ok()?;
        let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("");
        let downloaded_bytes = v.get("downloaded_bytes").and_then(|x| x.as_u64());
        let raw_total = v
            .get("total_bytes")
            .and_then(|x| x.as_u64())
            .or_else(|| v.get("total_bytes_estimate").and_then(|x| x.as_u64()));
        let speed_bps = v
            .get("speed")
            .and_then(|x| x.as_f64())
            .filter(|s| s.is_finite() && *s >= 0.0);

        let raw_eta = v.get("eta").and_then(|x| x.as_u64()).or_else(|| {
            v.get("eta")
                .and_then(|x| x.as_f64())
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(|f| f.round() as u64)
        });

        let ytdlp_percent = v
            .get("_percent")
            .and_then(|x| x.as_f64())
            .filter(|p| p.is_finite() && *p >= 0.0 && *p <= 100.0)
            .or_else(|| {
                let idx = v.get("fragment_index").and_then(|x| x.as_f64())?;
                let count = v.get("fragment_count").and_then(|x| x.as_f64())?;
                if count > 0.0 && idx >= 0.0 {
                    Some(((idx / count) * 100.0).clamp(0.0, 100.0))
                } else {
                    None
                }
            });

        // Reject bogus/stale total_bytes (e.g. 1024-byte init segment) smaller than downloaded
        // or equal to downloaded while yt-dlp still reports positive ETA.
        let consistent_reported_total = raw_total.filter(|&tot| {
            if tot == 0 {
                return false;
            }
            if let Some(dl) = downloaded_bytes {
                if tot < dl {
                    return false;
                }
                if status == "downloading" && tot == dl && raw_eta.is_some_and(|e| e > 0) {
                    return false;
                }
            }
            if status == "downloading" && ytdlp_percent.is_some_and(|p| p < 98.0) {
                if let Some(dl) = downloaded_bytes {
                    if (dl as f64 / tot as f64) > 0.99 {
                        return false;
                    }
                }
            }
            true
        });

        let computed_eta = raw_eta.or_else(|| match (downloaded_bytes, consistent_reported_total, speed_bps) {
            (Some(dl), Some(tot), Some(spd)) if tot > dl && spd > 0.0 => {
                Some(((tot - dl) as f64 / spd).round() as u64)
            }
            _ => None,
        });

        let effective_total = consistent_reported_total
            .or_else(|| match (downloaded_bytes, ytdlp_percent) {
                (Some(dl), Some(p)) if dl > 0 && p > 0.5 && p < 100.0 => {
                    Some(((dl as f64) / (p / 100.0)).round() as u64)
                }
                _ => None,
            })
            .or_else(|| match (downloaded_bytes, computed_eta, speed_bps) {
                (Some(dl), Some(eta), Some(spd)) if eta > 0 && spd > 0.0 => {
                    Some(dl.saturating_add(((eta as f64) * spd).round() as u64))
                }
                _ => None,
            });

        let percent = if status == "finished" {
            Some(100.0)
        } else if let Some(p) = ytdlp_percent.filter(|&p| {
            !(status == "downloading" && p >= 99.9 && computed_eta.is_some_and(|e| e > 0))
        }) {
            Some(p as f32)
        } else {
            match (downloaded_bytes, effective_total) {
                (Some(dl), Some(tot)) if tot > 0 => {
                    let raw = (dl as f64 / tot as f64) * 100.0;
                    let cap = if status == "downloading" { 99.9 } else { 100.0 };
                    Some(raw.clamp(0.0, cap) as f32)
                }
                _ => None,
            }
        };

        return Some(ParsedProgressLine::Download {
            percent,
            downloaded_bytes,
            total_bytes: effective_total,
            speed_bps,
            eta_sec: computed_eta,
        });
    }

    if let Some(json_str) = trimmed
        .strip_prefix("PP_PROG:")
        .or_else(|| trimmed.strip_prefix("postprocess:"))
    {
        let v: Value = serde_json::from_str(json_str.trim()).ok()?;
        let status = v
            .get("status")
            .and_then(|s| s.as_str())
            .unwrap_or("started")
            .to_string();
        return Some(ParsedProgressLine::Postprocess { status });
    }

    None
}

pub fn parse_final_filepath_line(line: &str) -> Option<PathBuf> {
    let trimmed = line.trim();
    let raw_path = trimmed.strip_prefix("FINAL_PATH:")?.trim();
    if raw_path.is_empty() {
        None
    } else {
        Some(PathBuf::from(raw_path))
    }
}

pub fn read_final_path_from_meta_file(meta_path: &Path) -> Option<PathBuf> {
    let content = fs::read_to_string(meta_path).ok()?;
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .next_back()
        .map(PathBuf::from)
}

fn find_recent_output_file(output_dir: &Path, started_at: SystemTime) -> Option<PathBuf> {
    let threshold = started_at
        .checked_sub(std::time::Duration::from_secs(2))
        .unwrap_or(started_at);
    let entries = fs::read_dir(output_dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !matches!(ext.as_str(), "mp4" | "mp3" | "m4a" | "mkv" | "webm") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if modified >= threshold {
            match &best {
                None => best = Some((modified, path)),
                Some((prev_t, _)) if modified > *prev_t => best = Some((modified, path)),
                _ => {}
            }
        }
    }
    best.map(|(_, p)| p)
}

async fn stream_lossy_lines<R, F>(reader: R, mut on_line: F)
where
    R: AsyncRead + Unpin,
    F: FnMut(String),
{
    let mut buf_reader = BufReader::new(reader);
    let mut buf = Vec::with_capacity(512);
    loop {
        buf.clear();
        match buf_reader.read_until(b'\n', &mut buf).await {
            Ok(0) => break,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                let line = String::from_utf8_lossy(&buf).into_owned();
                on_line(line);
            }
            Err(_) => break,
        }
    }
}

#[cfg(test)]
async fn read_lossy_lines<R: AsyncRead + Unpin>(reader: R) -> Vec<String> {
    let mut lines = Vec::new();
    stream_lossy_lines(reader, |line| lines.push(line)).await;
    lines
}

pub fn cleanup_temp_artifacts(dir: &Path, job_marker: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with(job_marker)
            && (name.ends_with(".part")
                || name.ends_with(".ytdl")
                || name.contains(".part-Frag"))
        {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn cleanup_job_temp_dir(temp_dir: &Path) {
    if !temp_dir.exists() {
        return;
    }
    for attempt in 0..5 {
        if fs::remove_dir_all(temp_dir).is_ok() {
            return;
        }
        if attempt < 4 {
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
    }
}

fn spawn_task<F>(fut: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(fut);
    } else {
        tauri::async_runtime::spawn(fut);
    }
}

fn now_unix_sec() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn default_ytdlp_runner(ctx: JobExecutionContext) -> RunnerFuture {
    Box::pin(async move {
        let ytdlp_exe = ctx.paths.ytdlp_exe();
        if !ytdlp_exe.exists() {
            return JobExecutionOutcome::Failed(
                AppError::new(
                    ErrorCode::MissingComponents,
                    "Не найден движок yt-dlp.exe",
                )
                .with_hint("Откройте «Компоненты» и установите недостающие движки"),
            );
        }

        if let Err(err) = fs::create_dir_all(&ctx.spec.output_dir) {
            return JobExecutionOutcome::Failed(
                AppError::new(
                    ErrorCode::DiskError,
                    "Не удалось создать папку для сохранения файла",
                )
                .with_detail(err.to_string()),
            );
        }

        let job_temp_dir = ctx.paths.job_temp_dir(&ctx.job_id);
        if let Err(err) = fs::create_dir_all(&job_temp_dir) {
            return JobExecutionOutcome::Failed(
                AppError::new(
                    ErrorCode::DiskError,
                    "Не удалось создать временную папку загрузки",
                )
                .with_detail(err.to_string()),
            );
        }

        let mut args = match build_download_args(&ctx.paths, &ctx.settings, &ctx.spec) {
            Ok(a) => a,
            Err(err) => {
                cleanup_job_temp_dir(&job_temp_dir);
                return JobExecutionOutcome::Failed(err);
            }
        };

        let final_meta_file = job_temp_dir.join("final_path.txt");

        // Inject progress/output/isolated-temp flags right before `-- <url>`.
        // Note: `--print` implies `--quiet` in yt-dlp, so `--progress` is mandatory.
        let insert_pos = args.len().saturating_sub(2);
        let extra = vec![
            "--newline".to_string(),
            "--progress".to_string(),
            "--progress-template".to_string(),
            "download:DL_PROG:%(progress)j".to_string(),
            "--progress-template".to_string(),
            "postprocess:PP_PROG:%(progress)j".to_string(),
            "--print".to_string(),
            "after_move:FINAL_PATH:%(filepath)s".to_string(),
            "--print-to-file".to_string(),
            "after_move:%(filepath)s".to_string(),
            final_meta_file.to_string_lossy().into_owned(),
            "--paths".to_string(),
            format!("temp:{}", job_temp_dir.display()),
        ];
        args.splice(insert_pos..insert_pos, extra);

        let job_started_at = SystemTime::now();

        let mut proc = match spawn_hidden_process(&ytdlp_exe, &args) {
            Ok(p) => p,
            Err(err) => {
                cleanup_job_temp_dir(&job_temp_dir);
                return JobExecutionOutcome::Failed(err);
            }
        };

        let kill_handle = proc.kill_handle();
        if let Ok(mut guard) = ctx.kill_slot.lock() {
            *guard = Some(kill_handle.clone());
        }

        if ctx.cancel_flag.load(Ordering::Acquire) {
            proc.kill_tree().await;
            cleanup_job_temp_dir(&job_temp_dir);
            return JobExecutionOutcome::Cancelled;
        }

        let stdout = proc.take_stdout();
        let stderr = proc.take_stderr();
        let final_path_slot: Arc<StdMutex<Option<PathBuf>>> = Arc::new(StdMutex::new(None));
        let final_path_out = final_path_slot.clone();
        let progress_out = ctx.on_progress.clone();
        let progress_err = ctx.on_progress.clone();

        let stdout_task = tokio::spawn(async move {
            if let Some(out) = stdout {
                stream_lossy_lines(out, |line| {
                    if let Some(fp) = parse_final_filepath_line(&line) {
                        if let Ok(mut guard) = final_path_out.lock() {
                            *guard = Some(fp);
                        }
                        return;
                    }
                    if let Some(parsed) = parse_ytdlp_progress_line(&line) {
                        progress_out(parsed);
                    }
                })
                .await;
            }
        });

        let final_path_err = final_path_slot.clone();
        let stderr_task = tokio::spawn(async move {
            let mut collected = String::new();
            if let Some(err_stream) = stderr {
                stream_lossy_lines(err_stream, |line| {
                    if let Some(fp) = parse_final_filepath_line(&line) {
                        if let Ok(mut guard) = final_path_err.lock() {
                            *guard = Some(fp);
                        }
                        return;
                    }
                    if let Some(parsed) = parse_ytdlp_progress_line(&line) {
                        progress_err(parsed);
                        return;
                    }
                    if collected.len() < 32 * 1024 {
                        if !collected.is_empty() {
                            collected.push('\n');
                        }
                        collected.push_str(&line);
                    }
                })
                .await;
            }
            collected
        });

        let wait_res = proc.wait().await;
        let _ = stdout_task.await;
        let stderr_text = stderr_task.await.unwrap_or_default();

        if let Ok(mut guard) = ctx.kill_slot.lock() {
            *guard = None;
        }

        if ctx.cancel_flag.load(Ordering::Acquire) {
            cleanup_job_temp_dir(&job_temp_dir);
            return JobExecutionOutcome::Cancelled;
        }

        // Read UTF-8 final_path.txt BEFORE wiping job_temp_dir.
        let meta_file_path = read_final_path_from_meta_file(&final_meta_file);
        cleanup_job_temp_dir(&job_temp_dir);

        match wait_res {
            Ok(status) if status.success() => {
                let stdout_path = final_path_slot
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
                    .filter(|p| p.is_file());
                let file_path = meta_file_path
                    .filter(|p| p.is_file())
                    .or(stdout_path)
                    .or_else(|| find_recent_output_file(&ctx.spec.output_dir, job_started_at));
                let file_size_bytes = file_path
                    .as_ref()
                    .and_then(|p| fs::metadata(p).ok())
                    .map(|m| m.len());
                JobExecutionOutcome::Completed {
                    file_path,
                    file_size_bytes,
                }
            }
            Ok(_) => JobExecutionOutcome::Failed(classify_ytdlp_stderr(&stderr_text)),
            Err(err) => JobExecutionOutcome::Failed(err),
        }
    })
}

struct ManagedJobEntry {
    snapshot: QueueJobSnapshot,
    cancel_flag: Arc<AtomicBool>,
    kill_slot: Arc<StdMutex<Option<ProcessKillHandle>>>,
}

struct QueueState {
    paths: AppPaths,
    settings: AppSettings,
    jobs: HashMap<String, ManagedJobEntry>,
    order: Vec<String>,
    pending: VecDeque<String>,
    running_count: usize,
}

pub struct DownloadQueueManager {
    state: Arc<Mutex<QueueState>>,
    notify: Arc<Notify>,
    event_cb: Arc<dyn Fn(QueueEvent) + Send + Sync>,
    runner: JobRunner,
}

impl DownloadQueueManager {
    pub fn new(
        paths: AppPaths,
        settings: AppSettings,
        event_cb: Arc<dyn Fn(QueueEvent) + Send + Sync>,
    ) -> Self {
        Self::with_runner(paths, settings, event_cb, Arc::new(default_ytdlp_runner))
    }

    pub fn with_runner(
        paths: AppPaths,
        settings: AppSettings,
        event_cb: Arc<dyn Fn(QueueEvent) + Send + Sync>,
        runner: JobRunner,
    ) -> Self {
        let state = Arc::new(Mutex::new(QueueState {
            paths,
            settings,
            jobs: HashMap::new(),
            order: Vec::new(),
            pending: VecDeque::new(),
            running_count: 0,
        }));
        let notify = Arc::new(Notify::new());

        let manager = Self {
            state,
            notify,
            event_cb,
            runner,
        };
        manager.start_scheduler();
        manager
    }

    fn start_scheduler(&self) {
        let state = self.state.clone();
        let notify = self.notify.clone();
        let event_cb = self.event_cb.clone();
        let runner = self.runner.clone();

        spawn_task(async move {
            loop {
                let mut to_launch: Vec<(
                    String,
                    AppPaths,
                    AppSettings,
                    DownloadJobSpec,
                    Arc<AtomicBool>,
                    Arc<StdMutex<Option<ProcessKillHandle>>>,
                    QueueJobSnapshot,
                )> = Vec::new();

                {
                    let mut guard = state.lock().await;
                    let limit = guard.settings.max_concurrent_downloads.clamp(1, 4) as usize;
                    while guard.running_count < limit {
                        let Some(next_id) = guard.pending.pop_front() else {
                            break;
                        };
                        let paths = guard.paths.clone();
                        let settings = guard.settings.clone();
                        let Some(entry) = guard.jobs.get_mut(&next_id) else {
                            continue;
                        };
                        if entry.snapshot.status != JobStatus::Queued {
                            continue;
                        }
                        entry.snapshot.status = JobStatus::Downloading;
                        let snap = entry.snapshot.clone();
                        let spec = snap.spec.clone();
                        let cancel_flag = entry.cancel_flag.clone();
                        let kill_slot = entry.kill_slot.clone();
                        guard.running_count += 1;
                        to_launch.push((
                            next_id,
                            paths,
                            settings,
                            spec,
                            cancel_flag,
                            kill_slot,
                            snap,
                        ));
                    }
                }

                for (job_id, paths, settings, spec, cancel_flag, kill_slot, snap) in to_launch {
                    event_cb(QueueEvent::JobUpdated(snap));

                    let state_ref = state.clone();
                    let notify_ref = notify.clone();
                    let cb_ref = event_cb.clone();
                    let runner_ref = runner.clone();
                    let job_id_for_prog = job_id.clone();

                    spawn_task(async move {
                        let state_prog = state_ref.clone();
                        let cb_prog = cb_ref.clone();

                        let on_progress: Arc<dyn Fn(ParsedProgressLine) + Send + Sync> =
                            Arc::new(move |parsed| {
                                let state_inner = state_prog.clone();
                                let cb_inner = cb_prog.clone();
                                let jid = job_id_for_prog.clone();
                                spawn_task(async move {
                                    let mut guard = state_inner.lock().await;
                                    let Some(entry) = guard.jobs.get_mut(&jid) else {
                                        return;
                                    };
                                    if !entry.snapshot.status.is_active() {
                                        return;
                                    }

                                    let mut changed_status = false;
                                    match parsed {
                                        ParsedProgressLine::Download {
                                            percent,
                                            downloaded_bytes,
                                            total_bytes,
                                            speed_bps,
                                            eta_sec,
                                        } => {
                                            entry.snapshot.status = JobStatus::Downloading;
                                            if let Some(p) = percent {
                                                entry.snapshot.percent = p;
                                            }
                                            if downloaded_bytes.is_some() {
                                                entry.snapshot.downloaded_bytes = downloaded_bytes;
                                            }
                                            if total_bytes.is_some() {
                                                entry.snapshot.total_bytes = total_bytes;
                                            } else if entry.snapshot.total_bytes.is_some_and(|old| {
                                                entry
                                                    .snapshot
                                                    .downloaded_bytes
                                                    .is_some_and(|dl| old < dl)
                                            }) {
                                                entry.snapshot.total_bytes = None;
                                            }
                                            entry.snapshot.speed_bps = speed_bps;
                                            entry.snapshot.eta_sec = eta_sec;
                                        }
                                        ParsedProgressLine::Postprocess { status } => {
                                            if status != "finished"
                                                && entry.snapshot.status != JobStatus::Postprocessing
                                            {
                                                entry.snapshot.status = JobStatus::Postprocessing;
                                                entry.snapshot.percent = 100.0;
                                                entry.snapshot.speed_bps = None;
                                                entry.snapshot.eta_sec = None;
                                                changed_status = true;
                                            }
                                        }
                                    }

                                    let prog = ProgressUpdate {
                                        job_id: jid,
                                        status: entry.snapshot.status,
                                        percent: entry.snapshot.percent,
                                        downloaded_bytes: entry.snapshot.downloaded_bytes,
                                        total_bytes: entry.snapshot.total_bytes,
                                        speed_bps: entry.snapshot.speed_bps,
                                        eta_sec: entry.snapshot.eta_sec,
                                    };
                                    let snap_opt = if changed_status {
                                        Some(entry.snapshot.clone())
                                    } else {
                                        None
                                    };
                                    drop(guard);

                                    cb_inner(QueueEvent::Progress(prog));
                                    if let Some(snap) = snap_opt {
                                        cb_inner(QueueEvent::JobUpdated(snap));
                                    }
                                });
                            });

                        let outcome = runner_ref(JobExecutionContext {
                            job_id: job_id.clone(),
                            paths,
                            settings,
                            spec,
                            cancel_flag,
                            kill_slot,
                            on_progress,
                        })
                        .await;

                        let updated_snap = {
                            let mut guard = state_ref.lock().await;
                            guard.running_count = guard.running_count.saturating_sub(1);
                            let snap = if let Some(entry) = guard.jobs.get_mut(&job_id) {
                                entry.snapshot.finished_at = Some(now_unix_sec());
                                entry.snapshot.speed_bps = None;
                                entry.snapshot.eta_sec = None;
                                match outcome {
                                    JobExecutionOutcome::Completed {
                                        file_path,
                                        file_size_bytes,
                                    } => {
                                        entry.snapshot.status = JobStatus::Completed;
                                        entry.snapshot.percent = 100.0;
                                        entry.snapshot.file_path = file_path;
                                        entry.snapshot.file_size_bytes = file_size_bytes;
                                        entry.snapshot.error = None;
                                    }
                                    JobExecutionOutcome::Failed(err) => {
                                        entry.snapshot.status = JobStatus::Failed;
                                        entry.snapshot.error = Some(err);
                                    }
                                    JobExecutionOutcome::Cancelled => {
                                        entry.snapshot.status = JobStatus::Cancelled;
                                        entry.snapshot.error = None;
                                    }
                                }
                                Some(entry.snapshot.clone())
                            } else {
                                None
                            };
                            snap
                        };

                        if let Some(snap) = updated_snap {
                            cb_ref(QueueEvent::JobUpdated(snap));
                        }
                        notify_ref.notify_one();
                    });
                }

                notify.notified().await;
            }
        });
    }

    pub async fn update_settings(&self, settings: AppSettings) {
        let mut guard = self.state.lock().await;
        guard.settings = settings;
        drop(guard);
        self.notify.notify_one();
    }

    pub async fn enqueue(&self, req: EnqueueRequest) -> Result<QueueJobSnapshot, AppError> {
        let safe_url = validate_http_url(&req.spec.url)?;
        let clip_range = if let Some(ref clip) = req.spec.clip {
            validate_clip_range(clip, req.duration_sec)?;
            Some(format_clip_display_range(clip)?)
        } else {
            None
        };

        let mut spec = req.spec;
        spec.url = safe_url.clone();

        let id = Uuid::new_v4().to_string();
        let snapshot = QueueJobSnapshot {
            id: id.clone(),
            url: safe_url,
            title: req.title,
            extractor: req.extractor,
            thumbnail_url: req.thumbnail_url,
            mode: spec.mode,
            quality_label: req.quality_label,
            clip_range,
            duration_sec: req.duration_sec,
            output_dir: spec.output_dir.clone(),
            status: JobStatus::Queued,
            percent: 0.0,
            downloaded_bytes: None,
            total_bytes: None,
            speed_bps: None,
            eta_sec: None,
            file_path: None,
            file_size_bytes: None,
            error: None,
            created_at: now_unix_sec(),
            finished_at: None,
            spec,
        };

        let entry = ManagedJobEntry {
            snapshot: snapshot.clone(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            kill_slot: Arc::new(StdMutex::new(None)),
        };

        {
            let mut guard = self.state.lock().await;
            guard.jobs.insert(id.clone(), entry);
            guard.order.push(id.clone());
            guard.pending.push_back(id);
        }

        (self.event_cb)(QueueEvent::JobUpdated(snapshot.clone()));
        self.notify.notify_one();

        Ok(snapshot)
    }

    pub async fn cancel(&self, job_id: &str) -> Result<QueueJobSnapshot, AppError> {
        let (snapshot, kill_handle_opt, was_queued) = {
            let mut guard = self.state.lock().await;
            let was_queued = guard
                .jobs
                .get(job_id)
                .is_some_and(|e| e.snapshot.status == JobStatus::Queued);
            if was_queued {
                guard.pending.retain(|id| id != job_id);
            }

            let Some(entry) = guard.jobs.get_mut(job_id) else {
                return Err(AppError::new(
                    ErrorCode::Internal,
                    "Задача загрузки не найдена в очереди",
                ));
            };

            entry.cancel_flag.store(true, Ordering::Release);
            let kill_handle = entry.kill_slot.lock().ok().and_then(|g| g.clone());

            if was_queued {
                entry.snapshot.status = JobStatus::Cancelled;
                entry.snapshot.finished_at = Some(now_unix_sec());
            }

            (entry.snapshot.clone(), kill_handle, was_queued)
        };

        if let Some(kh) = kill_handle_opt {
            kh.kill_tree();
        }

        if was_queued {
            (self.event_cb)(QueueEvent::JobUpdated(snapshot.clone()));
            self.notify.notify_one();
        }

        Ok(snapshot)
    }

    pub async fn retry(&self, job_id: &str) -> Result<QueueJobSnapshot, AppError> {
        let snapshot = {
            let mut guard = self.state.lock().await;
            let Some(entry) = guard.jobs.get_mut(job_id) else {
                return Err(AppError::new(
                    ErrorCode::Internal,
                    "Задача загрузки не найдена",
                ));
            };
            if entry.snapshot.status.is_active() {
                return Err(AppError::new(
                    ErrorCode::ActiveDownloads,
                    "Нельзя повторить активную загрузку",
                ));
            }

            entry.cancel_flag.store(false, Ordering::Release);
            if let Ok(mut ks) = entry.kill_slot.lock() {
                *ks = None;
            }
            entry.snapshot.status = JobStatus::Queued;
            entry.snapshot.percent = 0.0;
            entry.snapshot.downloaded_bytes = None;
            entry.snapshot.total_bytes = None;
            entry.snapshot.speed_bps = None;
            entry.snapshot.eta_sec = None;
            entry.snapshot.file_path = None;
            entry.snapshot.file_size_bytes = None;
            entry.snapshot.error = None;
            entry.snapshot.finished_at = None;
            let snap = entry.snapshot.clone();
            guard.pending.push_back(job_id.to_string());
            snap
        };

        (self.event_cb)(QueueEvent::JobUpdated(snapshot.clone()));
        self.notify.notify_one();
        Ok(snapshot)
    }

    pub async fn list_jobs(&self) -> Vec<QueueJobSnapshot> {
        let guard = self.state.lock().await;
        guard
            .order
            .iter()
            .rev()
            .filter_map(|id| guard.jobs.get(id).map(|e| e.snapshot.clone()))
            .collect()
    }

    pub async fn active_count(&self) -> usize {
        let guard = self.state.lock().await;
        guard
            .jobs
            .values()
            .filter(|e| e.snapshot.status.is_active())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_parse_ytdlp_progress_line_parses_downloading_and_postprocess_json() {
        let line1 = r#"download:{"status":"downloading","downloaded_bytes":1048576,"total_bytes":10485760,"speed":524288.0,"eta":17}"#;
        match parse_ytdlp_progress_line(line1).unwrap() {
            ParsedProgressLine::Download {
                percent,
                downloaded_bytes,
                total_bytes,
                speed_bps,
                eta_sec,
            } => {
                assert!((percent.unwrap() - 10.0).abs() < 0.05);
                assert_eq!(downloaded_bytes, Some(1048576));
                assert_eq!(total_bytes, Some(10485760));
                assert_eq!(speed_bps, Some(524288.0));
                assert_eq!(eta_sec, Some(17));
            }
            _ => panic!("expected Download"),
        }

        let line2 = r#"DL_PROG:{"status":"downloading","downloaded_bytes":500,"total_bytes":null,"total_bytes_estimate":1000,"speed":100.0,"eta":5}"#;
        match parse_ytdlp_progress_line(line2).unwrap() {
            ParsedProgressLine::Download {
                percent,
                total_bytes,
                ..
            } => {
                assert!((percent.unwrap() - 50.0).abs() < 0.05);
                assert_eq!(total_bytes, Some(1000));
            }
            _ => panic!("expected Download"),
        }

        let pp = r#"PP_PROG:{"status":"started","postprocessor":"Merger"}"#;
        match parse_ytdlp_progress_line(pp).unwrap() {
            ParsedProgressLine::Postprocess { status } => {
                assert_eq!(status, "started");
            }
            _ => panic!("expected Postprocess"),
        }

        // Regression: fragmented stream emits tiny bogus total_bytes (1024) while downloaded is 340 MB
        let bogus_total = r#"DL_PROG:{"status":"downloading","downloaded_bytes":356600000,"total_bytes":1024,"speed":318259.0,"eta":655,"_percent":62.5}"#;
        match parse_ytdlp_progress_line(bogus_total).unwrap() {
            ParsedProgressLine::Download {
                percent,
                downloaded_bytes,
                total_bytes,
                eta_sec,
                ..
            } => {
                assert_eq!(downloaded_bytes, Some(356_600_000));
                assert_eq!(eta_sec, Some(655));
                assert!(percent.unwrap() < 99.0);
                assert!((percent.unwrap() - 62.5).abs() < 0.1);
                assert!(total_bytes.is_none_or(|t| t >= 356_600_000));
            }
            _ => panic!("expected Download"),
        }

        // Regression: bogus total_bytes without _percent estimates from eta * speed instead of showing 1.0 KB / 100%
        let bogus_no_pct = r#"DL_PROG:{"status":"downloading","downloaded_bytes":10000000,"total_bytes_estimate":1024,"speed":500000.0,"eta":20}"#;
        match parse_ytdlp_progress_line(bogus_no_pct).unwrap() {
            ParsedProgressLine::Download {
                percent,
                total_bytes,
                ..
            } => {
                assert!((percent.unwrap() - 50.0).abs() < 0.5);
                assert_eq!(total_bytes, Some(20_000_000));
            }
            _ => panic!("expected Download"),
        }
    }

    #[test]
    fn test_parse_ytdlp_progress_line_ignores_non_progress_stdout() {
        assert!(parse_ytdlp_progress_line("[youtube] Extracting URL").is_none());
        assert!(parse_ytdlp_progress_line("FINAL_PATH:C:/Downloads/video.mp4").is_none());
        assert_eq!(
            parse_final_filepath_line("FINAL_PATH:C:/Downloads/video.mp4"),
            Some(PathBuf::from("C:/Downloads/video.mp4"))
        );
    }

    #[test]
    fn test_cleanup_temp_files_removes_part_and_ytdl_only_for_job_prefix() {
        let dir = TempDir::new().unwrap();
        let job_a_part = dir.path().join("job-a_video.mp4.part");
        let job_a_ytdl = dir.path().join("job-a_video.mp4.ytdl");
        let job_b_part = dir.path().join("job-b_other.mp4.part");
        let finished_mp4 = dir.path().join("job-a_final.mp4");

        fs::write(&job_a_part, b"part").unwrap();
        fs::write(&job_a_ytdl, b"ytdl").unwrap();
        fs::write(&job_b_part, b"keep-b").unwrap();
        fs::write(&finished_mp4, b"keep-final").unwrap();

        cleanup_temp_artifacts(dir.path(), "job-a");

        assert!(!job_a_part.exists());
        assert!(!job_a_ytdl.exists());
        assert!(job_b_part.exists());
        assert!(finished_mp4.exists());
    }

    #[tokio::test]
    async fn test_queue_respects_concurrency_limit_and_cancels_queued_job_immediately() {
        let dir = TempDir::new().unwrap();
        let paths = AppPaths::from_roots(
            dir.path().join("local"),
            dir.path().join("roaming"),
            dir.path().join("downloads"),
        );
        let mut settings = AppSettings::default_for_paths(&paths);
        settings.max_concurrent_downloads = 1;

        let started_titles: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));
        let release_flag = Arc::new(AtomicBool::new(false));

        let started_clone = started_titles.clone();
        let release_clone = release_flag.clone();
        let runner: JobRunner = Arc::new(move |ctx| {
            let started = started_clone.clone();
            let release = release_clone.clone();
            Box::pin(async move {
                started.lock().unwrap().push(ctx.job_id.clone());
                loop {
                    if ctx.cancel_flag.load(Ordering::Acquire) {
                        return JobExecutionOutcome::Cancelled;
                    }
                    if release.load(Ordering::Acquire) {
                        return JobExecutionOutcome::Completed {
                            file_path: Some(ctx.spec.output_dir.join("done.mp4")),
                            file_size_bytes: Some(1024),
                        };
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
        });

        let manager = DownloadQueueManager::with_runner(
            paths,
            settings,
            Arc::new(|_| {}),
            runner,
        );

        let make_req = |title: &str| EnqueueRequest {
            title: title.to_string(),
            extractor: "YouTube".to_string(),
            thumbnail_url: None,
            quality_label: "1080p".to_string(),
            duration_sec: Some(60),
            spec: DownloadJobSpec {
                url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
                output_dir: dir.path().join("downloads"),
                mode: OutputMode::VideoMp4,
                max_height: Some(1080),
                compatible_mp4: true,
                clip: None,
            },
        };

        let job1 = manager.enqueue(make_req("Job 1")).await.unwrap();
        let job2 = manager.enqueue(make_req("Job 2")).await.unwrap();

        for _ in 0..50 {
            if !started_titles.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(started_titles.lock().unwrap().as_slice(), &[job1.id.clone()]);

        let cancelled = manager.cancel(&job2.id).await.unwrap();
        assert_eq!(cancelled.status, JobStatus::Cancelled);

        release_flag.store(true, Ordering::Release);
        for _ in 0..100 {
            if manager.active_count().await == 0 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        let jobs = manager.list_jobs().await;
        let j1 = jobs.iter().find(|j| j.id == job1.id).unwrap();
        let j2 = jobs.iter().find(|j| j.id == job2.id).unwrap();
        assert_eq!(j1.status, JobStatus::Completed);
        assert_eq!(j2.status, JobStatus::Cancelled);
        assert_eq!(started_titles.lock().unwrap().len(), 1);
        assert_eq!(manager.active_count().await, 0);
    }

    #[test]
    fn test_queue_manager_initializes_outside_tokio_context() {
        let dir = TempDir::new().unwrap();
        let paths = AppPaths::from_roots(
            dir.path().join("local"),
            dir.path().join("roaming"),
            dir.path().join("downloads"),
        );
        let settings = AppSettings::default_for_paths(&paths);
        let _manager = DownloadQueueManager::new(paths, settings, Arc::new(|_| {}));
    }

    #[tokio::test]
    async fn test_read_lossy_lines_survives_cp1251_bytes_and_captures_final_path() {
        // Simulate yt-dlp on Russian Windows emitting CP1251 bytes followed by DL_PROG and FINAL_PATH
        let mut raw = Vec::new();
        raw.extend_from_slice(b"WARNING: \xd2\xe5\xf1\xf2 CP1251 line\r\n");
        raw.extend_from_slice(
            b"DL_PROG:{\"status\":\"downloading\",\"downloaded_bytes\":500,\"total_bytes\":1000,\"speed\":250.0,\"eta\":null}\r\n",
        );
        raw.extend_from_slice(b"FINAL_PATH:C:\\Downloads\\Video.mp4\r\n");

        let lines = read_lossy_lines(std::io::Cursor::new(raw)).await;
        assert_eq!(lines.len(), 3);
        assert_eq!(
            parse_final_filepath_line(&lines[2]),
            Some(PathBuf::from("C:\\Downloads\\Video.mp4"))
        );

        match parse_ytdlp_progress_line(&lines[1]).unwrap() {
            ParsedProgressLine::Download { eta_sec, .. } => {
                assert_eq!(eta_sec, Some(2));
            }
            _ => panic!("expected Download"),
        }
    }

    #[test]
    fn test_read_final_path_from_meta_file_reads_utf8_cyrillic_path() {
        let dir = TempDir::new().unwrap();
        let meta = dir.path().join("final_path.txt");
        let expected = dir
            .path()
            .join("Бесплатная модель Nvidia [ndnDOE98WY8].mp4");
        fs::write(&meta, format!("{}\r\n", expected.display())).unwrap();

        assert_eq!(read_final_path_from_meta_file(&meta), Some(expected));
    }
}
