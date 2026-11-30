use crate::error::{AppError, ErrorCode};
use crate::paths::AppPaths;
use crate::settings::{redact_proxy_url, redact_proxy_urls_in_text};
use reqwest::{Client, Proxy};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use zip::ZipArchive;

const USER_AGENT: &str = "youtube-desktop-downloader/0.1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineKind {
    YtDlp,
    Ffmpeg,
    Deno,
}

impl EngineKind {
    pub fn key(self) -> &'static str {
        match self {
            EngineKind::YtDlp => "yt_dlp",
            EngineKind::Ffmpeg => "ffmpeg",
            EngineKind::Deno => "deno",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            EngineKind::YtDlp => "yt-dlp",
            EngineKind::Ffmpeg => "FFmpeg + FFprobe",
            EngineKind::Deno => "Deno",
        }
    }

    pub fn all() -> [EngineKind; 3] {
        [EngineKind::YtDlp, EngineKind::Ffmpeg, EngineKind::Deno]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineStatus {
    pub kind: EngineKind,
    pub installed: bool,
    pub valid: bool,
    pub version: Option<String>,
    pub path: PathBuf,
    pub system_path: Option<PathBuf>,
    pub system_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentProgressEvent {
    pub kind: EngineKind,
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub updated_components: Option<Vec<EngineStatus>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkCheckItem {
    pub name: String,
    pub url: String,
    pub ok: bool,
    pub status_code: Option<u16>,
    pub latency_ms: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkDiagnosticsResult {
    pub ok: bool,
    pub proxy_used: Option<String>,
    pub checks: Vec<NetworkCheckItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct InstalledVersionRecord {
    tag: String,
    updated_at: i64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct VersionsManifest {
    engines: HashMap<String, InstalledVersionRecord>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: Option<u64>,
    digest: Option<String>,
}

pub fn parse_sha256_manifest(manifest: &str, asset_name: &str) -> Result<String, AppError> {
    let target_name = asset_name.trim();
    let non_empty_lines: Vec<&str> = manifest
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();

    for line in &non_empty_lines {
        // Format: `SHA256 (filename) = <64hex>`
        if let Some(rest) = line.strip_prefix("SHA256 (") {
            if let Some((name_part, hash_part)) = rest.split_once(") = ") {
                let candidate_name = name_part.trim().rsplit(['/', '\\']).next().unwrap_or("");
                let hash = hash_part.trim();
                if candidate_name.eq_ignore_ascii_case(target_name) && is_valid_sha256_hex(hash) {
                    return Ok(hash.to_ascii_lowercase());
                }
            }
        }

        // Format: `<64hex>  filename` or `<64hex> *filename`
        let mut parts = line.splitn(2, char::is_whitespace);
        if let (Some(hash_raw), Some(name_raw)) = (parts.next(), parts.next()) {
            let hash = hash_raw.trim();
            let clean_name = name_raw
                .trim()
                .trim_start_matches('*')
                .trim_start_matches("./")
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("");
            if clean_name.eq_ignore_ascii_case(target_name) && is_valid_sha256_hex(hash) {
                return Ok(hash.to_ascii_lowercase());
            }
        }
    }

    // Format: PowerShell `Get-FileHash | Format-List` (`Hash : <64hex>`, `Path : ...\<asset_name>`)
    let mut ps_hash: Option<String> = None;
    let mut ps_path_matches = false;
    let mut ps_saw_path = false;
    for line in &non_empty_lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("Hash") && is_valid_sha256_hex(val) {
                ps_hash = Some(val.to_ascii_lowercase());
            } else if key.eq_ignore_ascii_case("Path") {
                ps_saw_path = true;
                let file_part = val.rsplit(['/', '\\']).next().unwrap_or("");
                if file_part.eq_ignore_ascii_case(target_name) {
                    ps_path_matches = true;
                }
            }
        }
    }
    if let Some(hash) = ps_hash {
        if !ps_saw_path || ps_path_matches {
            return Ok(hash);
        }
    }

    // Single-line checksum files that only contain a 64-char hex digest.
    if non_empty_lines.len() == 1 && is_valid_sha256_hex(non_empty_lines[0]) {
        return Ok(non_empty_lines[0].to_ascii_lowercase());
    }

    Err(AppError::new(
        ErrorCode::NetworkTls,
        format!("Не найдена контрольная сумма SHA-256 для файла {asset_name}"),
    ))
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn verify_sha256_bytes(bytes: &[u8], expected_hex: &str) -> Result<(), AppError> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if !is_valid_sha256_hex(&expected) {
        return Err(AppError::new(
            ErrorCode::NetworkTls,
            "Получена некорректная эталонная контрольная сумма SHA-256",
        ));
    }

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual = format!("{:x}", hasher.finalize());

    if actual != expected {
        return Err(AppError::new(
            ErrorCode::NetworkTls,
            "Файл повреждён при скачивании (не совпал SHA-256)",
        )
        .with_hint("Повторите загрузку или проверьте прокси-подключение")
        .with_detail(format!("expected={expected}, actual={actual}")));
    }

    Ok(())
}

pub fn verify_sha256_file(path: &Path, expected_hex: &str) -> Result<(), AppError> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if !is_valid_sha256_hex(&expected) {
        return Err(AppError::new(
            ErrorCode::NetworkTls,
            "Получена некорректная эталонная контрольная сумма SHA-256",
        ));
    }

    let mut file = File::open(path).map_err(|err| {
        AppError::new(
            ErrorCode::DiskError,
            "Не удалось открыть скачанный файл для проверки SHA-256",
        )
        .with_detail(err.to_string())
    })?;

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read_len = file.read(&mut buf).map_err(|err| {
            AppError::new(
                ErrorCode::DiskError,
                "Ошибка чтения файла при проверке контрольной суммы",
            )
            .with_detail(err.to_string())
        })?;
        if read_len == 0 {
            break;
        }
        hasher.update(&buf[..read_len]);
    }

    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        return Err(AppError::new(
            ErrorCode::NetworkTls,
            "Скачанный компонент повреждён или подменён (ошибка SHA-256)",
        )
        .with_hint("Попробуйте повторить загрузку или сменить прокси")
        .with_detail(format!("expected={expected}, actual={actual}")));
    }

    Ok(())
}

pub fn extract_zip_binaries(
    zip_path: &Path,
    wanted_names: &[&str],
    dest_dir: &Path,
) -> Result<Vec<(String, PathBuf)>, AppError> {
    fs::create_dir_all(dest_dir).map_err(|err| {
        AppError::new(
            ErrorCode::DiskError,
            "Не удалось создать папку для распаковки компонентов",
        )
        .with_detail(err.to_string())
    })?;

    let file = File::open(zip_path).map_err(|err| {
        AppError::new(ErrorCode::DiskError, "Не удалось открыть архив компонента")
            .with_detail(err.to_string())
    })?;

    let mut archive = ZipArchive::new(file).map_err(|err| {
        AppError::new(
            ErrorCode::NetworkTls,
            "Архив компонента повреждён и не может быть распакован",
        )
        .with_detail(err.to_string())
    })?;

    let mut staged_parts: Vec<(String, PathBuf, PathBuf)> = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|err| {
            AppError::new(ErrorCode::NetworkTls, "Ошибка чтения записи внутри архива")
                .with_detail(err.to_string())
        })?;

        if entry.is_dir() {
            continue;
        }

        let entry_name = entry
            .name()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .to_string();

        let Some(matched_name) = wanted_names
            .iter()
            .copied()
            .find(|wanted| entry_name.eq_ignore_ascii_case(wanted))
        else {
            continue;
        };

        let target_path = dest_dir.join(matched_name);
        let part_path = dest_dir.join(format!("{matched_name}.extract.part"));
        let mut out = File::create(&part_path).map_err(|err| {
            AppError::new(
                ErrorCode::DiskError,
                format!("Не удалось создать временный файл для {matched_name}"),
            )
            .with_detail(err.to_string())
        })?;

        if let Err(err) = io::copy(&mut entry, &mut out) {
            let _ = fs::remove_file(&part_path);
            for (_, p, _) in &staged_parts {
                let _ = fs::remove_file(p);
            }
            return Err(AppError::new(
                ErrorCode::DiskError,
                format!("Ошибка распаковки файла {matched_name}"),
            )
            .with_detail(err.to_string()));
        }

        staged_parts.push((matched_name.to_string(), part_path, target_path));
    }

    for wanted in wanted_names {
        if !staged_parts
            .iter()
            .any(|(name, _, _)| name.eq_ignore_ascii_case(wanted))
        {
            for (_, p, _) in &staged_parts {
                let _ = fs::remove_file(p);
            }
            return Err(AppError::new(
                ErrorCode::NetworkTls,
                format!("В скачанном архиве отсутствует ожидаемый файл {wanted}"),
            ));
        }
    }

    let mut final_paths = Vec::with_capacity(staged_parts.len());
    for (name, part_path, target_path) in staged_parts {
        fs::rename(&part_path, &target_path).map_err(|err| {
            let _ = fs::remove_file(&part_path);
            AppError::new(
                ErrorCode::DiskError,
                format!("Не удалось переместить {name} в рабочую папку (возможно файл занят)"),
            )
            .with_detail(err.to_string())
        })?;
        final_paths.push((name, target_path));
    }

    Ok(final_paths)
}

pub fn install_verified_single_binary(
    part_path: &Path,
    target_path: &Path,
    expected_sha256: &str,
) -> Result<(), AppError> {
    if let Err(err) = verify_sha256_file(part_path, expected_sha256) {
        let _ = fs::remove_file(part_path);
        return Err(err);
    }

    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            let _ = fs::remove_file(part_path);
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось создать папку для установки компонента",
            )
            .with_detail(err.to_string())
        })?;
    }

    fs::rename(part_path, target_path).map_err(|err| {
        let _ = fs::remove_file(part_path);
        AppError::new(
            ErrorCode::DiskError,
            format!(
                "Не удалось обновить файл {} (возможно, он сейчас используется)",
                target_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("компонента")
            ),
        )
        .with_detail(err.to_string())
    })?;

    Ok(())
}

fn is_valid_windows_exe(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if meta.len() < 1024 {
        return false;
    }
    let mut header = [0u8; 2];
    file.read_exact(&mut header).is_ok() && header == [b'M', b'Z']
}

fn load_versions_manifest(paths: &AppPaths) -> VersionsManifest {
    let file_path = paths.versions_file();
    let Ok(raw) = fs::read_to_string(file_path) else {
        return VersionsManifest::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_versions_manifest(paths: &AppPaths, manifest: &VersionsManifest) -> Result<(), AppError> {
    fs::create_dir_all(&paths.bin_dir).map_err(|err| {
        AppError::new(ErrorCode::DiskError, "Не удалось создать папку bin")
            .with_detail(err.to_string())
    })?;
    let serialized = serde_json::to_string_pretty(manifest).map_err(|err| {
        AppError::new(
            ErrorCode::Internal,
            "Не удалось сериализовать версии компонентов",
        )
        .with_detail(err.to_string())
    })?;
    let tmp = paths.versions_file().with_extension("json.tmp");
    fs::write(&tmp, serialized).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        AppError::new(ErrorCode::DiskError, "Не удалось записать versions.json")
            .with_detail(err.to_string())
    })?;
    fs::rename(&tmp, paths.versions_file()).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        AppError::new(ErrorCode::DiskError, "Не удалось сохранить versions.json")
            .with_detail(err.to_string())
    })?;
    Ok(())
}

fn exe_names_for_kind(kind: EngineKind) -> &'static [&'static str] {
    match kind {
        EngineKind::YtDlp => &["yt-dlp.exe"],
        EngineKind::Ffmpeg => &["ffmpeg.exe", "ffprobe.exe"],
        EngineKind::Deno => &["deno.exe"],
    }
}

fn collect_system_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }

    if let Some(local_app) = dirs::data_local_dir() {
        dirs.push(local_app.join("Microsoft").join("WinGet").join("Links"));

        let winget_pkgs = local_app.join("Microsoft").join("WinGet").join("Packages");
        if let Ok(pkg_entries) = fs::read_dir(&winget_pkgs) {
            for pkg in pkg_entries.flatten() {
                let p = pkg.path();
                if p.is_dir() {
                    dirs.push(p.clone());
                    if let Ok(sub_entries) = fs::read_dir(&p) {
                        for sub in sub_entries.flatten() {
                            let sp = sub.path();
                            if sp.is_dir() {
                                dirs.push(sp.clone());
                                dirs.push(sp.join("bin"));
                            }
                        }
                    }
                }
            }
        }

        let py_root = local_app.join("Programs").join("Python");
        if let Ok(py_entries) = fs::read_dir(&py_root) {
            for py in py_entries.flatten() {
                let sp = py.path().join("Scripts");
                if sp.is_dir() {
                    dirs.push(sp);
                }
            }
        }
    }

    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join("scoop").join("shims"));
    }
    dirs.push(PathBuf::from(r"C:\ffmpeg\bin"));

    dirs
}

pub fn find_binary_in_dirs(
    kind: EngineKind,
    search_dirs: &[PathBuf],
    exclude_dir: &Path,
) -> Option<PathBuf> {
    let required = exe_names_for_kind(kind);
    let primary_name = required[0];

    for dir in search_dirs {
        if dir == exclude_dir {
            continue;
        }
        let all_valid = required
            .iter()
            .all(|exe| is_valid_windows_exe(&dir.join(exe)));
        if all_valid {
            return Some(dir.join(primary_name));
        }
    }

    None
}

fn probe_binary_version(kind: EngineKind, exe_path: &Path) -> Option<String> {
    if !is_valid_windows_exe(exe_path) {
        return None;
    }

    let arg = match kind {
        EngineKind::YtDlp => "--version",
        EngineKind::Ffmpeg => "-version",
        EngineKind::Deno => "--version",
    };

    let mut cmd = std::process::Command::new(exe_path);
    cmd.arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first_line = text.lines().next()?.trim();

    match kind {
        EngineKind::YtDlp => (!first_line.is_empty()).then(|| first_line.to_string()),
        EngineKind::Ffmpeg => first_line
            .strip_prefix("ffmpeg version ")
            .and_then(|rest| rest.split_whitespace().next())
            .map(ToString::to_string),
        EngineKind::Deno => first_line
            .strip_prefix("deno ")
            .and_then(|rest| rest.split_whitespace().next())
            .map(|v| format!("v{v}")),
    }
}

pub fn import_binaries_from_sources(
    paths: &AppPaths,
    sources: Vec<(EngineKind, PathBuf, Option<String>)>,
) -> Result<(), AppError> {
    paths.ensure_dirs()?;
    let mut manifest = load_versions_manifest(paths);

    for (kind, primary_src, detected_version) in sources {
        let Some(src_dir) = primary_src.parent() else {
            return Err(AppError::new(
                ErrorCode::DiskError,
                "Некорректный путь к найденному компоненту",
            ));
        };

        let required = exe_names_for_kind(kind);
        let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();

        for name in required {
            let src_file = src_dir.join(name);
            if !is_valid_windows_exe(&src_file) {
                for (p, _) in &staged {
                    let _ = fs::remove_file(p);
                }
                return Err(AppError::new(
                    ErrorCode::MissingComponents,
                    format!("Найденный на ПК файл {name} повреждён или отсутствует"),
                ));
            }
            let part_path = paths.bin_dir.join(format!("{name}.copy.part"));
            let target_path = paths.bin_dir.join(name);
            fs::copy(&src_file, &part_path).map_err(|err| {
                for (p, _) in &staged {
                    let _ = fs::remove_file(p);
                }
                let _ = fs::remove_file(&part_path);
                AppError::new(
                    ErrorCode::DiskError,
                    format!("Не удалось скопировать {name} в папку приложения"),
                )
                .with_detail(err.to_string())
            })?;
            staged.push((part_path, target_path));
        }

        for (part_path, target_path) in staged {
            fs::rename(&part_path, &target_path).map_err(|err| {
                let _ = fs::remove_file(&part_path);
                AppError::new(
                    ErrorCode::DiskError,
                    "Не удалось сохранить скопированный компонент (возможно, файл сейчас используется)",
                )
                .with_detail(err.to_string())
            })?;
        }

        let tag = detected_version
            .or_else(|| probe_binary_version(kind, &paths.bin_dir.join(required[0])))
            .unwrap_or_else(|| "установлен с ПК".to_string());

        let now_ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        manifest.engines.insert(
            kind.key().to_string(),
            InstalledVersionRecord {
                tag,
                updated_at: now_ts,
                sha256: "imported-from-pc".to_string(),
            },
        );
    }

    save_versions_manifest(paths, &manifest)
}

pub async fn import_system_components(
    paths: &AppPaths,
    targets: Vec<EngineKind>,
) -> Result<Vec<EngineStatus>, AppError> {
    let search_dirs = collect_system_search_dirs();
    let targets_list = if targets.is_empty() {
        EngineKind::all().to_vec()
    } else {
        targets
    };

    let mut to_import = Vec::new();
    for kind in targets_list {
        if let Some(src_path) = find_binary_in_dirs(kind, &search_dirs, &paths.bin_dir) {
            let ver = probe_binary_version(kind, &src_path);
            to_import.push((kind, src_path, ver));
        }
    }

    if to_import.is_empty() {
        return Err(AppError::new(
            ErrorCode::MissingComponents,
            "Подходящие компоненты не найдены на этом ПК",
        ));
    }

    let paths_clone = paths.clone();
    tokio::task::spawn_blocking(move || import_binaries_from_sources(&paths_clone, to_import))
        .await
        .map_err(|err| {
            AppError::new(ErrorCode::Internal, "Ошибка фонового копирования компонентов")
                .with_detail(err.to_string())
        })??;

    Ok(inspect_components(paths).await)
}

pub async fn inspect_components(paths: &AppPaths) -> Vec<EngineStatus> {
    let manifest = load_versions_manifest(paths);
    let search_dirs = collect_system_search_dirs();

    EngineKind::all()
        .into_iter()
        .map(|kind| {
            let (installed, valid, primary_path) = match kind {
                EngineKind::YtDlp => {
                    let p = paths.ytdlp_exe();
                    (p.exists(), is_valid_windows_exe(&p), p)
                }
                EngineKind::Ffmpeg => {
                    let ffmpeg = paths.ffmpeg_exe();
                    let ffprobe = paths.ffprobe_exe();
                    let installed = ffmpeg.exists() && ffprobe.exists();
                    let valid = is_valid_windows_exe(&ffmpeg) && is_valid_windows_exe(&ffprobe);
                    (installed, valid, ffmpeg)
                }
                EngineKind::Deno => {
                    let p = paths.deno_exe();
                    (p.exists(), is_valid_windows_exe(&p), p)
                }
            };

            let version = if installed && valid {
                manifest
                    .engines
                    .get(kind.key())
                    .map(|rec| rec.tag.clone())
                    .or_else(|| probe_binary_version(kind, &primary_path))
            } else {
                None
            };

            let system_path = find_binary_in_dirs(kind, &search_dirs, &paths.bin_dir);
            let system_version = system_path
                .as_deref()
                .and_then(|p| probe_binary_version(kind, p));

            EngineStatus {
                kind,
                installed,
                valid,
                version,
                path: primary_path,
                system_path,
                system_version,
            }
        })
        .collect()
}

fn normalize_proxy_for_reqwest(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return trimmed.to_string();
    };
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, suffix) = rest.split_at(auth_end);
    if let Some(at_idx) = authority.rfind('@') {
        let userinfo = &authority[..at_idx];
        let host = &authority[at_idx + 1..];
        let escaped_userinfo = userinfo.replace('@', "%40");
        format!("{scheme}://{escaped_userinfo}@{host}{suffix}")
    } else {
        trimmed.to_string()
    }
}

fn build_http_client(proxy: Option<&str>, timeout: Option<Duration>) -> Result<Client, AppError> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(20));

    if let Some(t) = timeout {
        builder = builder.timeout(t);
    }

    if let Some(raw_proxy) = proxy.map(str::trim).filter(|s| !s.is_empty()) {
        let normalized = normalize_proxy_for_reqwest(raw_proxy);
        let p = Proxy::all(&normalized).map_err(|err| {
            AppError::new(
                ErrorCode::InvalidSettings,
                "Не удалось применить настройки прокси для HTTP-клиента",
            )
            .with_detail(redact_proxy_urls_in_text(&err.to_string()))
        })?;
        builder = builder.proxy(p);
    }

    builder.build().map_err(|err| {
        AppError::new(
            ErrorCode::NetworkTls,
            "Не удалось инициализировать сетевой клиент",
        )
        .with_detail(redact_proxy_urls_in_text(&err.to_string()))
    })
}

async fn fetch_release_json(client: &Client, repo: &str) -> Result<GithubRelease, AppError> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = client.get(&url).send().await.map_err(|err| {
        AppError::new(
            ErrorCode::NetworkTls,
            format!("Не удалось подключиться к GitHub для загрузки {repo}"),
        )
        .with_hint("Проверьте интернет-соединение или укажите рабочий прокси")
        .with_detail(redact_proxy_urls_in_text(&err.to_string()))
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::new(
            ErrorCode::NetworkTls,
            format!("GitHub вернул ошибку {status} при запросе релиза {repo}"),
        )
        .with_hint("Если GitHub заблокирован или сработал лимит запросов, включите прокси и повторите")
        .with_detail(redact_proxy_urls_in_text(&body)));
    }

    resp.json::<GithubRelease>().await.map_err(|err| {
        AppError::new(
            ErrorCode::NetworkTls,
            format!("Не удалось разобрать ответ GitHub для {repo}"),
        )
        .with_detail(redact_proxy_urls_in_text(&err.to_string()))
    })
}

async fn resolve_asset_sha256(
    client: &Client,
    release: &GithubRelease,
    asset: &GithubAsset,
    checksum_asset_name: Option<&str>,
) -> Result<String, AppError> {
    if let Some(manifest_name) = checksum_asset_name {
        if let Some(sum_asset) = release
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(manifest_name))
        {
            let text = client
                .get(&sum_asset.browser_download_url)
                .send()
                .await
                .map_err(|err| {
                    AppError::new(
                        ErrorCode::NetworkTls,
                        "Не удалось скачать файл контрольных сумм SHA-256",
                    )
                    .with_detail(redact_proxy_urls_in_text(&err.to_string()))
                })?
                .error_for_status()
                .map_err(|err| {
                    AppError::new(
                        ErrorCode::NetworkTls,
                        "Сервер вернул ошибку при скачивании контрольных сумм SHA-256",
                    )
                    .with_detail(redact_proxy_urls_in_text(&err.to_string()))
                })?
                .text()
                .await
                .map_err(|err| {
                    AppError::new(
                        ErrorCode::NetworkTls,
                        "Не удалось прочитать файл контрольных сумм SHA-256",
                    )
                    .with_detail(redact_proxy_urls_in_text(&err.to_string()))
                })?;

            if let Ok(parsed) = parse_sha256_manifest(&text, &asset.name) {
                return Ok(parsed);
            }
        }
    }

    if let Some(digest) = &asset.digest {
        if let Some(hex_hash) = digest.strip_prefix("sha256:") {
            let trimmed = hex_hash.trim();
            if is_valid_sha256_hex(trimmed) {
                return Ok(trimmed.to_ascii_lowercase());
            }
        }
    }

    Err(AppError::new(
        ErrorCode::NetworkTls,
        format!("В релизе {} не найдена SHA-256 сумма для {}", release.tag_name, asset.name),
    ))
}

async fn download_to_part<F>(
    client: &Client,
    url: &str,
    part_path: &Path,
    kind: EngineKind,
    total_hint: Option<u64>,
    on_progress: &F,
) -> Result<(), AppError>
where
    F: Fn(ComponentProgressEvent) + Send + Sync,
{
    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            AppError::new(ErrorCode::DiskError, "Не удалось подготовить папку для загрузки")
                .with_detail(err.to_string())
        })?;
    }

    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|err| {
            AppError::new(
                ErrorCode::NetworkTls,
                format!("Ошибка сети при скачивании {}", kind.display_name()),
            )
            .with_hint("Проверьте соединение или укажите прокси")
            .with_detail(redact_proxy_urls_in_text(&err.to_string()))
        })?
        .error_for_status()
        .map_err(|err| {
            AppError::new(
                ErrorCode::NetworkTls,
                format!("Сервер отклонил загрузку {}", kind.display_name()),
            )
            .with_detail(redact_proxy_urls_in_text(&err.to_string()))
        })?;

    let total_bytes = resp.content_length().or(total_hint);
    on_progress(ComponentProgressEvent {
        kind,
        stage: "downloading".to_string(),
        downloaded_bytes: 0,
        total_bytes,
        updated_components: None,
    });

    let mut file = tokio::fs::File::create(part_path).await.map_err(|err| {
        AppError::new(
            ErrorCode::DiskError,
            "Не удалось создать временный файл компонента",
        )
        .with_detail(err.to_string())
    })?;

    let mut downloaded: u64 = 0;
    let mut last_report = Instant::now();

    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if let Err(err) = file.write_all(&chunk).await {
                    drop(file);
                    let _ = fs::remove_file(part_path);
                    return Err(AppError::new(
                        ErrorCode::DiskError,
                        "Ошибка записи скачанного компонента на диск",
                    )
                    .with_detail(err.to_string()));
                }
                downloaded += chunk.len() as u64;
                if last_report.elapsed() >= Duration::from_millis(120) {
                    last_report = Instant::now();
                    on_progress(ComponentProgressEvent {
                        kind,
                        stage: "downloading".to_string(),
                        downloaded_bytes: downloaded,
                        total_bytes,
                        updated_components: None,
                    });
                }
            }
            Ok(None) => break,
            Err(err) => {
                drop(file);
                let _ = fs::remove_file(part_path);
                return Err(AppError::new(
                    ErrorCode::NetworkTls,
                    format!("Связь прервалась при скачивании {}", kind.display_name()),
                )
                .with_hint("Проверьте стабильность сети или прокси и попробуйте снова")
                .with_detail(redact_proxy_urls_in_text(&err.to_string())));
            }
        }
    }

    if let Err(err) = file.flush().await {
        drop(file);
        let _ = fs::remove_file(part_path);
        return Err(AppError::new(
            ErrorCode::DiskError,
            "Не удалось завершить запись файла компонента на диск",
        )
        .with_detail(err.to_string()));
    }

    on_progress(ComponentProgressEvent {
        kind,
        stage: "verifying".to_string(),
        downloaded_bytes: downloaded,
        total_bytes,
        updated_components: None,
    });

    Ok(())
}

fn select_release_asset<'a>(
    kind: EngineKind,
    assets: &'a [GithubAsset],
) -> Option<&'a GithubAsset> {
    match kind {
        EngineKind::YtDlp => assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("yt-dlp.exe")),
        EngineKind::Ffmpeg => assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("ffmpeg-master-latest-win64-gpl.zip"))
            .or_else(|| {
                assets.iter().find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.starts_with("ffmpeg-n-")
                        && lower.ends_with("-win64-gpl.zip")
                        && !lower.contains("-shared")
                })
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.starts_with("ffmpeg-")
                        && lower.ends_with("-win64-gpl.zip")
                        && !lower.contains("-shared")
                })
            }),
        EngineKind::Deno => assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("deno-x86_64-pc-windows-msvc.zip")),
    }
}

pub async fn install_or_update_components<F>(
    paths: &AppPaths,
    proxy: Option<&str>,
    targets: Vec<EngineKind>,
    on_progress: F,
) -> Result<Vec<EngineStatus>, AppError>
where
    F: Fn(ComponentProgressEvent) + Send + Sync,
{
    paths.ensure_dirs()?;
    let client = build_http_client(proxy, None)?;
    let mut manifest = load_versions_manifest(paths);

    let targets_to_install = if targets.is_empty() {
        EngineKind::all().to_vec()
    } else {
        targets
    };

    for kind in targets_to_install {
        let (repo, fallback_name, checksum_asset_name, zip_binaries): (
            &str,
            &str,
            Option<&str>,
            Option<&[&str]>,
        ) = match kind {
            EngineKind::YtDlp => (
                "yt-dlp/yt-dlp",
                "yt-dlp.exe",
                Some("SHA2-256SUMS"),
                None,
            ),
            EngineKind::Ffmpeg => (
                "BtbN/FFmpeg-Builds",
                "ffmpeg-win64-gpl.zip",
                Some("checksums.sha256"),
                Some(&["ffmpeg.exe", "ffprobe.exe"]),
            ),
            EngineKind::Deno => (
                "denoland/deno",
                "deno-x86_64-pc-windows-msvc.zip",
                Some("deno-x86_64-pc-windows-msvc.zip.sha256sum"),
                Some(&["deno.exe"]),
            ),
        };

        on_progress(ComponentProgressEvent {
            kind,
            stage: "checking".to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            updated_components: None,
        });

        let release = fetch_release_json(&client, repo).await?;
        let asset = select_release_asset(kind, &release.assets).ok_or_else(|| {
            AppError::new(
                ErrorCode::NetworkTls,
                format!(
                    "В последнем релизе {} не найден файл {fallback_name}",
                    release.tag_name
                ),
            )
        })?;

        let expected_sha =
            resolve_asset_sha256(&client, &release, asset, checksum_asset_name).await?;
        let part_path = paths.bin_dir.join(format!("{}.part", asset.name));

        download_to_part(
            &client,
            &asset.browser_download_url,
            &part_path,
            kind,
            asset.size,
            &on_progress,
        )
        .await?;

        if let Some(wanted) = zip_binaries {
            if let Err(err) = verify_sha256_file(&part_path, &expected_sha) {
                let _ = fs::remove_file(&part_path);
                return Err(err);
            }
            on_progress(ComponentProgressEvent {
                kind,
                stage: "extracting".to_string(),
                downloaded_bytes: asset.size.unwrap_or(0),
                total_bytes: asset.size,
                updated_components: None,
            });
            let extract_res = extract_zip_binaries(&part_path, wanted, &paths.bin_dir);
            let _ = fs::remove_file(&part_path);
            extract_res?;
        } else {
            install_verified_single_binary(&part_path, &paths.ytdlp_exe(), &expected_sha)?;
        }

        let now_ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        manifest.engines.insert(
            kind.key().to_string(),
            InstalledVersionRecord {
                tag: release.tag_name,
                updated_at: now_ts,
                sha256: expected_sha,
            },
        );
        save_versions_manifest(paths, &manifest)?;

        let refreshed = inspect_components(paths).await;
        on_progress(ComponentProgressEvent {
            kind,
            stage: "done".to_string(),
            downloaded_bytes: asset.size.unwrap_or(0),
            total_bytes: asset.size,
            updated_components: Some(refreshed),
        });
    }

    Ok(inspect_components(paths).await)
}

pub async fn check_network_connectivity(proxy: Option<&str>) -> NetworkDiagnosticsResult {
    let proxy_used = proxy
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(redact_proxy_url);

    let client = match build_http_client(proxy, Some(Duration::from_secs(12))) {
        Ok(c) => c,
        Err(err) => {
            return NetworkDiagnosticsResult {
                ok: false,
                proxy_used,
                checks: vec![NetworkCheckItem {
                    name: "Инициализация сетевого подключения".to_string(),
                    url: String::new(),
                    ok: false,
                    status_code: None,
                    latency_ms: 0,
                    error: Some(err.message),
                }],
            };
        }
    };

    let probes = [
        ("GitHub API (скачивание движков)", "https://api.github.com/rate_limit"),
        ("YouTube (проверка доступа)", "https://www.youtube.com/generate_204"),
    ];

    let mut checks = Vec::with_capacity(probes.len());
    for (name, url) in probes {
        let start = Instant::now();
        match client.get(url).send().await {
            Ok(resp) => {
                let code = resp.status().as_u16();
                let ok = resp.status().is_success() || code == 204;
                checks.push(NetworkCheckItem {
                    name: name.to_string(),
                    url: url.to_string(),
                    ok,
                    status_code: Some(code),
                    latency_ms: start.elapsed().as_millis() as u64,
                    error: if ok {
                        None
                    } else {
                        Some(format!("Сервер ответил кодом HTTP {code}"))
                    },
                });
            }
            Err(err) => {
                checks.push(NetworkCheckItem {
                    name: name.to_string(),
                    url: url.to_string(),
                    ok: false,
                    status_code: None,
                    latency_ms: start.elapsed().as_millis() as u64,
                    error: Some(redact_proxy_urls_in_text(&err.to_string())),
                });
            }
        }
    }

    let ok = checks.iter().all(|c| c.ok);
    NetworkDiagnosticsResult {
        ok,
        proxy_used,
        checks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::io::Write;
    use tempfile::TempDir;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_parse_sha256_manifest_handles_ytdlp_and_deno_formats() {
        let ytdlp_hash = "a".repeat(64);
        let deno_hash = "B".repeat(64);
        let manifest = format!(
            "{ytdlp_hash}  yt-dlp.exe\n{deno_hash} *deno-x86_64-pc-windows-msvc.zip\n"
        );

        assert_eq!(
            parse_sha256_manifest(&manifest, "yt-dlp.exe").unwrap(),
            ytdlp_hash
        );
        assert_eq!(
            parse_sha256_manifest(&manifest, "deno-x86_64-pc-windows-msvc.zip").unwrap(),
            deno_hash.to_ascii_lowercase()
        );
        assert!(parse_sha256_manifest(&manifest, "missing.exe").is_err());
    }

    #[test]
    fn test_verify_sha256_fails_on_mismatch_case_insensitive_on_match() {
        let payload = b"universal-media-downloader-binary";
        let mut hasher = Sha256::new();
        hasher.update(payload);
        let expected = format!("{:x}", hasher.finalize());

        assert!(verify_sha256_bytes(payload, &expected.to_ascii_uppercase()).is_ok());
        assert!(verify_sha256_bytes(payload, &"0".repeat(64)).is_err());
    }

    #[test]
    fn test_extract_zip_binary_extracts_ffmpeg_and_ffprobe_from_nested_bin_dir() {
        let dir = TempDir::new().unwrap();
        let zip_path = dir.path().join("ffmpeg.zip");

        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip_writer = zip::ZipWriter::new(file);
            let options = SimpleFileOptions::default();

            zip_writer
                .start_file("ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe", options)
                .unwrap();
            zip_writer.write_all(b"MZffmpeg-bin").unwrap();

            zip_writer
                .start_file("ffmpeg-master-latest-win64-gpl/bin/ffprobe.exe", options)
                .unwrap();
            zip_writer.write_all(b"MZffprobe-bin").unwrap();

            zip_writer
                .start_file("ffmpeg-master-latest-win64-gpl/README.txt", options)
                .unwrap();
            zip_writer.write_all(b"ignore").unwrap();

            zip_writer.finish().unwrap();
        }

        let extracted = extract_zip_binaries(
            &zip_path,
            &["ffmpeg.exe", "ffprobe.exe"],
            dir.path(),
        )
        .unwrap();

        assert_eq!(extracted.len(), 2);
        assert_eq!(fs::read(dir.path().join("ffmpeg.exe")).unwrap(), b"MZffmpeg-bin");
        assert_eq!(fs::read(dir.path().join("ffprobe.exe")).unwrap(), b"MZffprobe-bin");
        assert!(!dir.path().join("README.txt").exists());
    }

    #[test]
    fn test_atomic_replace_preserves_existing_binary_when_sha_fails() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("yt-dlp.exe");
        let part = dir.path().join("yt-dlp.exe.part");

        fs::write(&target, b"good").unwrap();
        fs::write(&part, b"corrupted-partial-download").unwrap();

        let err = install_verified_single_binary(&part, &target, &"f".repeat(64)).unwrap_err();
        assert_eq!(err.code, crate::error::ErrorCode::NetworkTls);
        assert_eq!(fs::read(&target).unwrap(), b"good");
        assert!(!part.exists());
    }

    #[tokio::test]
    async fn test_inspect_components_detects_missing_and_corrupted_binaries() {
        let dir = TempDir::new().unwrap();
        let paths = AppPaths::from_roots(
            dir.path().join("local"),
            dir.path().join("roaming"),
            dir.path().join("downloads"),
        );
        paths.ensure_dirs().unwrap();

        // Write a corrupted (tiny non-MZ) yt-dlp.exe, valid-looking MZ payload >= 1KB for deno.exe
        fs::write(paths.ytdlp_exe(), b"not-an-exe").unwrap();
        let mut fake_mz = vec![b'M', b'Z'];
        fake_mz.resize(2048, 0);
        fs::write(paths.deno_exe(), &fake_mz).unwrap();

        let statuses = inspect_components(&paths).await;
        let ytdlp = statuses.iter().find(|s| s.kind == EngineKind::YtDlp).unwrap();
        let ffmpeg = statuses.iter().find(|s| s.kind == EngineKind::Ffmpeg).unwrap();
        let deno = statuses.iter().find(|s| s.kind == EngineKind::Deno).unwrap();

        assert!(ytdlp.installed);
        assert!(!ytdlp.valid);
        assert!(!ffmpeg.installed);
        assert!(!ffmpeg.valid);
        assert!(deno.installed);
        assert!(deno.valid);
    }

    #[test]
    fn test_parse_sha256_manifest_handles_powershell_get_filehash_format() {
        let ps_manifest = "\r\nAlgorithm : SHA256\r\nHash      : CBA84B26E0DF5AE7F74FC66B86A95B866872A86292EBD84FA1E959927EDD93BF\r\nPath      : C:\\a\\deno\\deno\\target\\release\\deno-x86_64-pc-windows-msvc.zip\r\n\r\n";
        assert_eq!(
            parse_sha256_manifest(ps_manifest, "deno-x86_64-pc-windows-msvc.zip").unwrap(),
            "cba84b26e0df5ae7f74fc66b86a95b866872a86292ebd84fa1e959927edd93bf"
        );
        assert!(parse_sha256_manifest(ps_manifest, "other.zip").is_err());
    }

    #[test]
    fn test_select_ffmpeg_release_asset_picks_static_win64_gpl_zip() {
        let assets = vec![
            GithubAsset {
                name: "ffmpeg-N-129410-g7deb6639f9-win64-gpl-shared.zip".to_string(),
                browser_download_url: "https://example.com/shared.zip".to_string(),
                size: Some(100),
                digest: None,
            },
            GithubAsset {
                name: "ffmpeg-N-129410-g7deb6639f9-win64-lgpl.zip".to_string(),
                browser_download_url: "https://example.com/lgpl.zip".to_string(),
                size: Some(100),
                digest: None,
            },
            GithubAsset {
                name: "ffmpeg-N-129410-g7deb6639f9-win64-gpl.zip".to_string(),
                browser_download_url: "https://example.com/gpl.zip".to_string(),
                size: Some(200),
                digest: None,
            },
        ];

        let selected = select_release_asset(EngineKind::Ffmpeg, &assets).unwrap();
        assert_eq!(selected.name, "ffmpeg-N-129410-g7deb6639f9-win64-gpl.zip");
    }

    #[tokio::test]
    async fn test_detect_system_binaries_and_import_to_bin_dir() {
        let dir = TempDir::new().unwrap();
        let sys_dir = dir.path().join("system_tools");
        fs::create_dir_all(&sys_dir).unwrap();

        let mut fake_mz = vec![b'M', b'Z'];
        fake_mz.resize(2048, 0);
        fs::write(sys_dir.join("yt-dlp.exe"), &fake_mz).unwrap();
        fs::write(sys_dir.join("ffmpeg.exe"), &fake_mz).unwrap();
        fs::write(sys_dir.join("ffprobe.exe"), &fake_mz).unwrap();

        let paths = AppPaths::from_roots(
            dir.path().join("local"),
            dir.path().join("roaming"),
            dir.path().join("downloads"),
        );
        paths.ensure_dirs().unwrap();

        let found_yt = find_binary_in_dirs(EngineKind::YtDlp, &[sys_dir.clone()], &paths.bin_dir);
        let found_ff = find_binary_in_dirs(EngineKind::Ffmpeg, &[sys_dir.clone()], &paths.bin_dir);
        assert_eq!(found_yt, Some(sys_dir.join("yt-dlp.exe")));
        assert_eq!(found_ff, Some(sys_dir.join("ffmpeg.exe")));

        import_binaries_from_sources(
            &paths,
            vec![
                (EngineKind::YtDlp, sys_dir.join("yt-dlp.exe"), Some("2026.11.23".to_string())),
                (EngineKind::Ffmpeg, sys_dir.join("ffmpeg.exe"), Some("9.1".to_string())),
            ],
        )
        .unwrap();

        let statuses = inspect_components(&paths).await;
        let yt = statuses.iter().find(|s| s.kind == EngineKind::YtDlp).unwrap();
        let ff = statuses.iter().find(|s| s.kind == EngineKind::Ffmpeg).unwrap();
        assert!(yt.installed && yt.valid);
        assert_eq!(yt.version.as_deref(), Some("2026.11.23"));
        assert!(ff.installed && ff.valid);
        assert!(paths.ffprobe_exe().is_file());
    }
}
