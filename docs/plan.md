# Universal Media Downloader (`youtube-desktop-downloader`) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a self-contained Windows desktop application (`Tauri v2` + Rust + React/TypeScript) that auto-installs/updates `yt-dlp.exe`, `ffmpeg.exe`/`ffprobe.exe`, and `deno.exe`, supports custom proxies and cookies, downloads video/audio from any `yt-dlp`-supported site, supports time-range clipping, and keeps a searchable SQLite download history.

**Architecture:** The React/TypeScript frontend communicates via typed Tauri IPC commands and events with an async Rust core (`src-tauri/src/`). The Rust core manages persistent settings and SQLite history in `%APPDATA%`, downloads and SHA-256-verifies external engine binaries into `%LOCALAPPDATA%`, builds explicit `yt-dlp.exe` CLI invocations (`--ffmpeg-location`, `--js-runtimes deno:...`, `--progress-template`), runs a bounded download queue with Windows process-tree cancellation, and maps errors into structured Russian user messages.

**Tech Stack:** Tauri v2 (NSIS Windows bundler), Rust (`tokio`, `reqwest` with socks/rustls, `sha2`, `zip`, `rusqlite` bundled, `serde`, `serde_json`, `windows-sys` for Job Object process termination), React 19, TypeScript, Vite, Tailwind CSS, shadcn/ui, Zustand, Vitest, Cargo test.

**Spec:** [spec.md](file:///C:/Users/danil/.gemini/antigravity/brain/1af7bcc6-dbee-43cf-9768-eb76872856d8/spec.md)

## Global Constraints

- Target OS: Windows 10 (`1803+`) / Windows 11 64-bit; zero preinstalled runtime tools required on end-user machines.
- Managed engine paths live strictly in `%LOCALAPPDATA%\youtube-desktop-downloader\bin` (`yt-dlp.exe`, `ffmpeg.exe`, `ffprobe.exe`, `deno.exe`); settings, `cookies.txt`, and `history.db` live in `%APPDATA%\youtube-desktop-downloader`.
- All `yt-dlp.exe` calls pass explicit `--ffmpeg-location`, `--js-runtimes deno:<path>`, `--no-playlist`, `--http-chunk-size 10M`, `--socket-timeout 30`, `--retries 20`, `--fragment-retries 20`, `--no-mtime`, and `--windows-filenames`.
- Proxy credentials (`user:pass@`) MUST be redacted in all diagnostic logs, error details, and UI logs.
- No subtitles support and no batch playlist downloads in MVP; pure playlist URLs return `PLAYLIST_UNSUPPORTED`.
- Component updates are blocked while active download jobs are running.

## Review Focus

- **Proxy URL with special characters or password leakage in logs:** User enters `http://user:p@ss@host:8080` or `socks5://...` -> validator and redactor must preserve credentials for `--proxy` while masking `***:***@` in every log and IPC error payload (`Task 1`, `Task 2`).
- **Clipping two different time ranges from the same video:** User downloads `00:10-00:25` and then `01:00-01:15` of the same URL -> output filenames must include sanitized clip bounds (`[00-00-10_00-00-25]`) so files never overwrite each other or contain illegal `:` on Windows (`Task 3`).
- **Cancelling an active merge/transcode leaves `ffmpeg.exe` holding a file lock:** Cancelling mid-postprocess on Windows must kill the entire process tree (not just `yt-dlp.exe`), otherwise `.part`/`.mp4` stays locked and undeletable (`Task 4`).
- **Pure playlist URL pasted instead of a single video:** `--dump-single-json` returns `entries` without stream `formats` -> probe must classify cleanly as `PLAYLIST_UNSUPPORTED` rather than panicking or treating missing formats as `UNAVAILABLE` (`Task 3`).
- **Partial/corrupted engine download or wrong SHA-256 over flaky proxy:** Interrupted download of `yt-dlp.exe` / `ffmpeg` / `deno` must fail verification in a `.part` temp file and never overwrite an existing working binary in `bin/` (`Task 2`).

---

### File Structure Map

```text
youtube-desktop-downloader/
├── package.json
├── tsconfig.json
├── vite.config.ts
├── vitest.config.ts
├── tailwind.config.ts
├── src/
│   ├── main.tsx
│   ├── App.tsx
│   ├── api/
│   │   └── tauri.ts                 # Typed invoke wrappers + event listeners
│   ├── store/
│   │   └── appStore.ts              # Zustand store for queue, settings, components, history
│   ├── utils/
│   │   ├── timeRange.ts             # Time string parsing/formatting & clip validation
│   │   └── formatBytes.ts           # Human-readable size/speed/ETA formatting
│   └── components/
│       ├── SetupWizardModal.tsx     # First-run proxy + 1-click engine installer
│       ├── DownloaderView.tsx       # URL input, probe preview, quality/MP4/clip controls, active queue
│       ├── TimeRangePicker.tsx      # Clip start/end inputs + validation + keyframe toggle
│       ├── QueueList.tsx            # Active/queued job progress cards + cancel/open/retry
│       ├── HistoryView.tsx          # Searchable/filterable SQLite history + disk existence check
│       ├── ComponentsView.tsx       # Binary versions, SHA status, update triggers
│       └── SettingsView.tsx         # Download dir, concurrency, proxy + test button, cookies + Netscape drop
├── tests/
│   ├── timeRange.test.ts
│   └── appStore.test.ts
└── src-tauri/
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── capabilities/
    │   └── default.json
    └── src/
        ├── main.rs
        ├── lib.rs                   # Tauri builder, managed AppState, command registration
        ├── error.rs                 # Structured AppError + ErrorCode + stderr classifier
        ├── paths.rs                 # AppPaths (%LOCALAPPDATA% / %APPDATA% / Downloads)
        ├── settings.rs              # Settings model, proxy URL validation/redaction, Netscape cookie validator
        ├── components.rs            # GitHub release fetch, proxy-aware download, SHA-256 verify, zip extract, atomic swap
        ├── ytdlp_cmd.rs             # Probe JSON parser, format summary, command builder, clip filename template
        ├── process.rs               # Windows Job Object spawn & tree-kill + temp artifact cleanup
        ├── queue.rs                 # Bounded tokio worker queue, JSON progress parser, cancellation
        ├── history.rs               # SQLite history store + file existence probe
        └── commands.rs              # Tauri #[tauri::command] entrypoints
```

---

### Task 1: Project Scaffold, App Paths, and Settings/Proxy Store

**Files:**
- Create: `package.json`, `vite.config.ts`, `vitest.config.ts`, `tsconfig.json`, `tailwind.config.ts`
- Create: `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`
- Create: `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/error.rs`, `src-tauri/src/paths.rs`, `src-tauri/src/settings.rs`

**Interfaces:**
- Produces (`error.rs`): `pub enum ErrorCode`, `pub struct AppError { pub code: ErrorCode, pub message: String, pub hint: Option<String>, pub detail: Option<String> }`
- Produces (`paths.rs`): `pub struct AppPaths { pub bin_dir: PathBuf, pub data_dir: PathBuf, pub log_dir: PathBuf, pub default_downloads_dir: PathBuf }`, `AppPaths::resolve() -> Result<AppPaths, AppError>`, methods `ytdlp_exe()`, `ffmpeg_exe()`, `ffprobe_exe()`, `deno_exe()`, `versions_file()`, `settings_file()`, `history_db()`, `imported_cookies_file()`
- Produces (`settings.rs`): `pub enum ProxyMode { Direct, Custom }`, `pub enum CookieMode { None, Browser, File }`, `pub enum BrowserKind { Firefox, Chrome, Edge, Brave }`, `pub struct AppSettings`, `validate_proxy_url(raw: &str) -> Result<String, AppError>`, `redact_proxy_url(raw: &str) -> String`, `validate_netscape_cookies(content: &str) -> Result<(), AppError>`, `SettingsStore::load/save`

- [ ] **Step 1: Initialize project manifests and Tauri v2 configuration**

Create `package.json` (React 19, Vite, TypeScript, Tailwind, Zustand, `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-opener`, Vitest), `src-tauri/Cargo.toml` (`tauri = "2"`, `tokio`, `reqwest`, `sha2`, `zip`, `rusqlite` with `bundled`, `serde`, `serde_json`, `windows-sys`), and `src-tauri/tauri.conf.json` (product name `Universal Media Downloader`, NSIS target, `webviewInstallMode` set to `downloadBootstrapper`).

- [ ] **Step 2: Write failing Rust unit tests for paths, proxy validation/redaction, settings persistence, and Netscape cookie check**

In `src-tauri/src/settings.rs` (`#[cfg(test)] mod tests`):
- `test_validate_proxy_accepts_http_and_socks5` (including password with `@` when URL-encoded or standard `http://user:pass@127.0.0.1:8080`, `socks5h://127.0.0.1:1080`)
- `test_validate_proxy_rejects_ftp_or_missing_host`
- `test_redact_proxy_masks_credentials_preserving_scheme_and_host` (`http://user:secret@1.2.3.4:8080` -> `http://***:***@1.2.3.4:8080`, also handles credentials containing `@` via `rfind('@')`)
- `test_validate_netscape_cookies_rejects_json_or_empty_and_accepts_valid_lines`
- `test_settings_roundtrip_persists_to_temp_dir`

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml settings::tests`
Expected: FAIL (module/functions not yet implemented).

- [ ] **Step 4: Implement `error.rs`, `paths.rs`, and `settings.rs`**

Implement atomic settings writes (write `settings.json.tmp` then rename), `redact_proxy_url` using scheme split + `rfind('@')` so passwords with `@` do not leak, and `validate_netscape_cookies` checking at least one 7-column tab-separated Netscape cookie entry.

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml`
Expected: PASS for all Task 1 tests.

- [ ] **Step 6: Commit**

```bash
git add package.json tsconfig.json vite.config.ts vitest.config.ts tailwind.config.ts src-tauri/
git commit -m "chore: scaffold Tauri v2 app, paths, error types, and settings store"
```

---

### Task 2: Component Manager (`yt-dlp`, `ffmpeg`, `deno`), SHA-256 Verification, and Network Diagnostics

**Files:**
- Create: `src-tauri/src/components.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `AppPaths`, `AppSettings`, `AppError`, `redact_proxy_url`
- Produces (`components.rs`):
  - `pub enum EngineKind { YtDlp, Ffmpeg, Deno }`
  - `pub struct EngineStatus { pub kind: EngineKind, pub installed: bool, pub version: Option<String>, pub path: PathBuf }`
  - `pub struct ComponentProgressEvent { pub kind: EngineKind, pub stage: String, pub downloaded_bytes: u64, pub total_bytes: Option<u64> }`
  - `pub fn parse_sha256_manifest(manifest: &str, asset_name: &str) -> Result<String, AppError>`
  - `pub fn verify_sha256_bytes(bytes: &[u8], expected_hex: &str) -> Result<(), AppError>`
  - `pub async fn inspect_components(paths: &AppPaths) -> Vec<EngineStatus>`
  - `pub async fn install_or_update_components<F>(paths: &AppPaths, proxy: Option<&str>, targets: Vec<EngineKind>, on_progress: F) -> Result<Vec<EngineStatus>, AppError>`
  - `pub async fn check_network_connectivity(proxy: Option<&str>) -> NetworkDiagnosticsResult`

- [ ] **Step 1: Write failing unit tests for SHA-256 manifest parsing, verification, ZIP extraction, and atomic binary replacement**

In `src-tauri/src/components.rs` (`#[cfg(test)] mod tests`):
- `test_parse_sha256_manifest_handles_ytdlp_and_deno_formats` (e.g. `<64hex>  yt-dlp.exe` and `<64hex> *deno-x86_64-pc-windows-msvc.zip`)
- `test_verify_sha256_fails_on_mismatch_case_insensitive_on_match`
- `test_extract_zip_binary_extracts_ffmpeg_and_ffprobe_from_nested_bin_dir` (build an in-memory zip with `ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe` and `ffprobe.exe` -> extracts both flat into target temp dir)
- `test_atomic_replace_preserves_existing_binary_when_sha_fails` (create existing `yt-dlp.exe` with `b"good"`, attempt bad SHA download -> original `b"good"` intact, no leftover `.part` file)

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml components::tests`
Expected: FAIL.

- [ ] **Step 3: Implement `components.rs`**

- Build `reqwest::Client` respecting `proxy` (supports `http://`, `https://`, `socks5://`, `socks5h://`) with user-agent header required by GitHub API (`youtube-desktop-downloader`).
- Fetch latest release metadata from GitHub Releases API (`yt-dlp/yt-dlp`, `BtbN/FFmpeg-Builds`, `denoland/deno`); extract expected SHA-256 from `SHA2-256SUMS` / `.sha256sum` / GitHub asset `digest` (`sha256:...`).
- Download into `bin/<name>.part`, verify SHA-256, extract ZIP executables for FFmpeg (`ffmpeg.exe`, `ffprobe.exe`) and Deno (`deno.exe`), then atomically rename into `bin/`. Record versions in `versions.json`.
- Implement `check_network_connectivity` probing GitHub API + `https://www.youtube.com/generate_204` through configured proxy and returning redacted latency/status.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml components::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/components.rs src-tauri/src/lib.rs
git commit -m "feat: add proxy-aware component installer with SHA-256 verification"
```

---

### Task 3: Universal URL Probe Parser, Format Summary, Time-Range Clipping, and Command Builder

**Files:**
- Create: `src-tauri/src/ytdlp_cmd.rs`
- Modify: `src-tauri/src/error.rs` (add `classify_ytdlp_stderr(stderr: &str) -> AppError`)

**Interfaces:**
- Consumes: `AppPaths`, `AppSettings`, `AppError`
- Produces (`ytdlp_cmd.rs`):
  - `pub enum OutputMode { VideoMp4, AudioMp3, AudioM4a }`
  - `pub struct ClipRange { pub start: String, pub end: String, pub force_keyframes: bool }`
  - `pub struct VideoProbeResult { pub url: String, pub id: String, pub title: String, pub extractor: String, pub channel: Option<String>, pub duration_sec: Option<u64>, pub thumbnail_url: Option<String>, pub is_live: bool, pub available_heights: Vec<u32> }`
  - `pub struct DownloadJobSpec { pub url: String, pub output_dir: PathBuf, pub mode: OutputMode, pub max_height: Option<u32>, pub compatible_mp4: bool, pub clip: Option<ClipRange> }`
  - `pub fn validate_clip_range(clip: &ClipRange, duration_sec: Option<u64>) -> Result<(u64, Option<u64>), AppError>`
  - `pub fn parse_probe_json(raw_json: &str, source_url: &str) -> Result<VideoProbeResult, AppError>`
  - `pub fn build_probe_args(paths: &AppPaths, settings: &AppSettings, url: &str) -> Vec<String>`
  - `pub fn build_download_args(paths: &AppPaths, settings: &AppSettings, spec: &DownloadJobSpec) -> Result<Vec<String>, AppError>`

- [ ] **Step 1: Write failing unit tests for probe JSON parsing, playlist rejection, clip validation, universal command args, and error classification**

In `src-tauri/src/ytdlp_cmd.rs` and `src-tauri/src/error.rs`:
- `test_parse_probe_json_extracts_universal_metadata_and_sorted_heights` (handles YouTube and non-YouTube JSON where some optional fields like `channel` or `duration` may be `null`)
- `test_parse_probe_json_rejects_pure_playlist_with_playlist_unsupported` (JSON with `"_type": "playlist"` and `"entries": [...]`, no `"formats"` -> `ErrorCode::PlaylistUnsupported`)
- `test_parse_probe_json_rejects_active_live_stream` (`is_live: true` -> `ErrorCode::LiveStream`)
- `test_validate_clip_range_parses_mm_ss_and_hh_mm_ss_and_inf`
- `test_validate_clip_range_rejects_start_ge_end_or_beyond_duration`
- `test_build_download_args_includes_clip_section_sanitized_filename_and_resilience_flags` (asserts `--download-sections "*00:01:10-00:02:45"`, `--windows-filenames`, filename template contains `[00-01-10_00-02-45]`, `--http-chunk-size 10M`, `--js-runtimes deno:...`, `--ffmpeg-location ...`)
- `test_build_download_args_compatible_mp4_sets_h264_aac_sort_and_audio_mp3_sets_extract_audio`
- `test_classify_ytdlp_stderr_maps_bot_tls_unavailable_and_redacts_proxy`

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml ytdlp_cmd::tests error::tests`
Expected: FAIL.

- [ ] **Step 3: Implement `ytdlp_cmd.rs` and `classify_ytdlp_stderr` in `error.rs`**

- Enforce URL scheme check (`http://` or `https://` only — reject arbitrary local file/flag injection like `--exec` in URL input!).
- Use `--no-playlist` and `--dump-single-json` during probe; extract unique descending video heights from `formats` where `vcodec != "none"`.
- Build `--output` template safely: standard `%(title).180B [%(id)s].%(ext)s`; clipped `%(title).160B [%(id)s] [<start_sanitized>_<end_sanitized>].%(ext)s`.
- Support `cookies.txt` (copied into `paths.imported_cookies_file()`) and `--cookies-from-browser <browser>`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml ytdlp_cmd::tests error::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/ytdlp_cmd.rs src-tauri/src/error.rs
git commit -m "feat: add universal yt-dlp JSON probe, clip validation, and command builder"
```

---

### Task 4: Windows Process-Tree Control, Progress Parser, and Download Queue

**Files:**
- Create: `src-tauri/src/process.rs`, `src-tauri/src/queue.rs`

**Interfaces:**
- Consumes: `AppPaths`, `AppSettings`, `DownloadJobSpec`, `build_download_args`, `classify_ytdlp_stderr`, `HistoryStore` (wired via trait or callback in `Task 6`)
- Produces (`process.rs`):
  - `pub struct ManagedProcess` (assigns Windows Job Object `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` via `windows-sys`, exposes `kill_tree()`), `spawn_hidden_process(exe: &Path, args: &[String]) -> Result<ManagedProcess, AppError>` (with `CREATE_NO_WINDOW` so no black console window flashes on Windows!)
- Produces (`queue.rs`):
  - `pub enum JobStatus { Queued, Downloading, Postprocessing, Completed, Failed, Cancelled }`
  - `pub struct ProgressUpdate { pub job_id: String, pub status: JobStatus, pub percent: f32, pub downloaded_bytes: Option<u64>, pub total_bytes: Option<u64>, pub speed_bps: Option<f64>, pub eta_sec: Option<u64> }`
  - `pub fn parse_ytdlp_progress_line(line: &str) -> Option<ParsedProgressLine>`
  - `pub fn parse_final_filepath_line(line: &str) -> Option<PathBuf>`
  - `pub fn cleanup_temp_artifacts(dir: &Path, job_marker: &str)` / `.part`/`.ytdl` cleanup
  - `pub struct DownloadQueueManager` (`enqueue`, `cancel`, `retry`, `list_jobs`, `active_count`)

- [ ] **Step 1: Write failing tests for progress JSON line parsing, final file capture, and cancellation cleanup**

In `src-tauri/src/queue.rs` (`#[cfg(test)] mod tests`):
- `test_parse_ytdlp_progress_line_parses_downloading_and_postprocess_json` (handles `download:{"status":"downloading","downloaded_bytes":1048576,"total_bytes":10485760,"speed":524288.0,"eta":17}` and `total_bytes_estimate` fallback when `total_bytes` is null)
- `test_parse_ytdlp_progress_line_ignores_non_progress_stdout`
- `test_queue_respects_concurrency_limit_and_cancels_queued_job_immediately`
- `test_cleanup_temp_files_removes_part_and_ytdl_only_for_job_prefix` (use isolated temp subdir per job or `--paths temp:<job_temp_dir>` so cancelling one job never deletes another concurrent job's files!)

*Design lock-in:* pass `--paths "temp:<job_temp_dir>"` to `yt-dlp.exe` and final `--paths "home:<output_dir>"` so temp/intermediate streams for each job stay strictly isolated in `%LOCALAPPDATA%\youtube-desktop-downloader\tmp\<job_id>\` and can be wiped cleanly on cancel/failure without touching user's Downloads folder!

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml queue::tests`
Expected: FAIL.

- [ ] **Step 3: Implement `process.rs` and `queue.rs`**

- `process.rs`: use `CREATE_NO_WINDOW` (`0x08000000`) and attach spawned process to a Windows Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, so dropping or explicitly terminating the handle kills `yt-dlp.exe` and any child `ffmpeg.exe` simultaneously.
- `queue.rs`: pass `--print "after_move:FINAL_PATH:%(filepath)s"` alongside `--progress-template "download:DL_PROG:%(progress)j"` and `--progress-template "postprocess:PP_PROG:%(progress)j"` so exact final output file path and progress come cleanly from stdout. Bounded semaphore limits concurrent active jobs (`settings.max_concurrent_downloads`).

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml queue::tests process::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/process.rs src-tauri/src/queue.rs
git commit -m "feat: add download queue, progress parser, and Windows process-tree cancellation"
```

---

### Task 5: SQLite Download History Store

**Files:**
- Create: `src-tauri/src/history.rs`

**Interfaces:**
- Consumes: `AppPaths`, `AppError`, `OutputMode`, `JobStatus`
- Produces (`history.rs`):
  - `pub struct HistoryEntry { pub id: String, pub url: String, pub title: String, pub extractor: String, pub thumbnail_url: Option<String>, pub mode: OutputMode, pub quality_label: String, pub clip_range: Option<String>, pub file_path: Option<PathBuf>, pub file_exists: bool, pub file_size_bytes: Option<u64>, pub duration_sec: Option<u64>, pub status: JobStatus, pub error_message: Option<String>, pub created_at: i64, pub finished_at: Option<i64> }`
  - `pub struct HistoryQuery { pub search: Option<String>, pub extractor: Option<String>, pub status: Option<JobStatus>, pub limit: usize, pub offset: usize }`
  - `pub struct HistoryStore` (`open(db_path: &Path)`, `insert_or_update`, `query`, `delete_entry(id, delete_file)`, `clear(delete_files)`)

- [ ] **Step 1: Write failing tests for SQLite migrations, insert/query/search, `file_exists` probe, and delete**

In `src-tauri/src/history.rs` (`#[cfg(test)] mod tests`):
- `test_history_store_inserts_and_filters_by_search_extractor_and_status`
- `test_history_query_reports_file_exists_false_when_missing_on_disk`
- `test_delete_entry_respects_delete_file_flag` (deletes only DB row when `delete_file=false`; removes real temp file when `delete_file=true`)

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml history::tests`
Expected: FAIL.

- [ ] **Step 3: Implement `history.rs`**

Initialize schema idempotently with `CREATE TABLE IF NOT EXISTS downloads (...)` and index on `created_at DESC`; inspect `Path::exists()` when hydrating `HistoryEntry` responses.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml history::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/history.rs
git commit -m "feat: add SQLite download history store with disk presence checks"
```

---

### Task 6: Tauri IPC Commands, State Wiring, and Typed Frontend API

**Files:**
- Create: `src-tauri/src/commands.rs`, `src/api/tauri.ts`, `src/store/appStore.ts`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/capabilities/default.json`

**Interfaces:**
- Consumes: `AppPaths`, `SettingsStore`, `components`, `ytdlp_cmd`, `DownloadQueueManager`, `HistoryStore`
- Produces: Tauri IPC commands (`get_bootstrap_state`, `inspect_components`, `install_components`, `save_settings`, `test_network`, `import_cookies_file`, `probe_url`, `enqueue_download`, `cancel_download`, `retry_download`, `list_queue`, `query_history`, `delete_history_entry`, `clear_history`, `open_downloaded_file`, `reveal_in_folder`) and typed TypeScript client in `src/api/tauri.ts`.

- [ ] **Step 1: Implement `commands.rs`, wire `AppState` in `lib.rs`, and configure capability permissions**

Ensure `install_components` rejects with a clear `AppError` if `queue.active_count() > 0`. Wire queue progress and completion events (`download://progress`, `download://updated`, `components://progress`) to emit to Tauri window and persist completed/failed entries to `HistoryStore`.

- [ ] **Step 2: Write TypeScript types/wrappers (`src/api/tauri.ts`) and Zustand store (`src/store/appStore.ts`) + failing store test**

In `tests/appStore.test.ts`: test `applyProgressEvent` updates matching job without mutating unrelated items and clears/updates state on history reload.

- [ ] **Step 3: Verify Rust compiles and TypeScript unit tests + typecheck pass**

Run:
`cargo check --manifest-path src-tauri/Cargo.toml`
`npx tsc --noEmit`
`npx vitest run tests/appStore.test.ts`
Expected: PASS across all three.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/commands.rs src-tauri/src/lib.rs src-tauri/capabilities/default.json src/api/tauri.ts src/store/appStore.ts tests/appStore.test.ts
git commit -m "feat: wire Tauri IPC commands, event bridge, and Zustand app store"
```

---

### Task 7: Frontend Core UI — First-Run Setup Wizard, Universal Downloader, Clipping, and Queue

**Files:**
- Create: `src/utils/timeRange.ts`, `src/utils/formatBytes.ts`, `tests/timeRange.test.ts`
- Create: `src/components/SetupWizardModal.tsx`, `src/components/TimeRangePicker.tsx`, `src/components/DownloaderView.tsx`, `src/components/QueueList.tsx`
- Modify: `src/App.tsx`, `src/main.tsx`

**Interfaces:**
- Consumes: `src/api/tauri.ts`, `src/store/appStore.ts`
- Produces (`src/utils/timeRange.ts`): `parseTimecodeToSeconds(raw: string): number | null`, `validateClipInputs(start: string, end: string, toEnd: boolean, durationSec?: number | null): { valid: boolean; error?: string }`

- [ ] **Step 1: Write failing Vitest unit tests for `timeRange.ts` and `formatBytes.ts`**

In `tests/timeRange.test.ts`:
- `parses mm:ss and hh:mm:ss cleanly`
- `rejects invalid chars, >59 seconds, start >= end, and end > duration`
- `accepts toEnd=true mapped to inf`

- [ ] **Step 2: Run Vitest to verify failure**

Run: `npx vitest run tests/timeRange.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `timeRange.ts`, `formatBytes.ts`, and core UI components**

- `SetupWizardModal.tsx`: opens automatically when any required component is missing; lets user configure optional Proxy first, then 1-click **"Установить компоненты"** showing per-engine progress.
- `DownloaderView.tsx`: URL bar + paste button + **«Найти видео»** probe; displays card with thumbnail, title, site badge, duration; dynamic quality selector, format (`MP4` / `MP3` / `M4A`), **«Совместимый MP4 (H.264 + AAC)»** switch, folder selector, and embedded `TimeRangePicker`.
- `QueueList.tsx`: clean cards with progress bars, speed/ETA, **Cancel**, **Retry**, **Open**, **Show in folder**, and collapsible error details + one-click action hints (e.g. jump to Cookies or Proxy settings when `BOT_CHECK` / `NETWORK_TLS` occurs).

- [ ] **Step 4: Run Vitest, typecheck, and Vite production build**

Run: `npx vitest run && npx tsc --noEmit && npm run build`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/ tests/
git commit -m "feat: add first-run setup wizard, universal downloader UI, clip picker, and queue"
```

---

### Task 8: History View, Settings (Proxy/Cookies/Diagnostics), Component Manager, and Installer Verification

**Files:**
- Create: `src/components/HistoryView.tsx`, `src/components/ComponentsView.tsx`, `src/components/SettingsView.tsx`
- Modify: `src/App.tsx`

**Interfaces:**
- Consumes: `src/api/tauri.ts`, `src/store/appStore.ts`

- [ ] **Step 1: Implement `HistoryView.tsx`, `ComponentsView.tsx`, `SettingsView.tsx`, and navigation shell in `App.tsx`**

- `HistoryView.tsx`: instant search bar, site/status filters, status badge, *"Файл перемещён или удалён"* indicator when `file_exists === false`, *"Открыть"*, *"Папка"*, *"Повторить"*, *"Удалить"* (with optional delete-from-disk checkbox).
- `ComponentsView.tsx`: shows exact version & path of `yt-dlp.exe`, `ffmpeg.exe`, `deno.exe`; **"Проверить и обновить"** disabled cleanly during active downloads.
- `SettingsView.tsx`: default download folder, max concurrent downloads (`1–4`), proxy config + **"Проверить связь"** diagnostic readout (GitHub + YouTube check), cookies selector (`None` / `Browser` with clear Windows Chromium caveat / `cookies.txt` drag-and-drop with 3-step guide).

- [ ] **Step 2: Run full frontend & backend test suites**

Run:
`npx vitest run`
`npx tsc --noEmit`
`cargo test --manifest-path src-tauri/Cargo.toml`
Expected: All tests pass with 0 warnings/errors.

- [ ] **Step 3: Build production NSIS installer and verify clean execution**

Run: `npm run tauri build`
Expected: Succeeds and outputs `src-tauri/target/release/bundle/nsis/*-setup.exe`.

- [ ] **Step 4: Smoke-test the built app end-to-end on clean environment**

Verify manually in the built binary:
1. Missing `bin/` triggers Setup Wizard; optional proxy applies to downloading `yt-dlp.exe`, `ffmpeg.exe`/`ffprobe.exe`, and `deno.exe`.
2. Probe & download of a YouTube URL (with proxy/cookies if needed) and a non-YouTube URL (e.g. TikTok).
3. Clip download (`00:00:05`–`00:00:15`) produces unique filename with sanitized brackets and exact cut.
4. Cancel mid-download leaves no orphaned `ffmpeg.exe` or `.part` files in Downloads.
5. History records persist across restart and detect manually deleted files.

- [ ] **Step 5: Final commit**

```bash
git add src/ src-tauri/
git commit -m "feat: add history, settings, diagnostics, and complete Tauri v2 build"
```
