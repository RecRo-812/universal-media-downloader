use crate::error::{AppError, ErrorCode};
use crate::paths::AppPaths;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    Direct,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CookieMode {
    None,
    Browser,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserKind {
    Firefox,
    Chrome,
    Edge,
    Brave,
}

impl BrowserKind {
    pub fn as_ytdlp_arg(self) -> &'static str {
        match self {
            BrowserKind::Firefox => "firefox",
            BrowserKind::Chrome => "chrome",
            BrowserKind::Edge => "edge",
            BrowserKind::Brave => "brave",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub download_dir: PathBuf,
    pub proxy_mode: ProxyMode,
    pub proxy_url: Option<String>,
    pub cookie_mode: CookieMode,
    pub cookie_browser: BrowserKind,
    pub max_concurrent_downloads: u8,
    pub compatible_mp4_default: bool,
}

impl AppSettings {
    pub fn default_for_paths(paths: &AppPaths) -> Self {
        Self::default_for_downloads(&paths.default_downloads_dir)
    }

    pub fn default_for_downloads(default_downloads: &Path) -> Self {
        Self {
            download_dir: default_downloads.to_path_buf(),
            proxy_mode: ProxyMode::Direct,
            proxy_url: None,
            cookie_mode: CookieMode::None,
            cookie_browser: BrowserKind::Firefox,
            max_concurrent_downloads: 2,
            compatible_mp4_default: true,
        }
    }

    pub fn effective_proxy(&self) -> Option<&str> {
        match self.proxy_mode {
            ProxyMode::Direct => None,
            ProxyMode::Custom => self.proxy_url.as_deref().filter(|s| !s.trim().is_empty()),
        }
    }
}

pub fn validate_proxy_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Введите адрес прокси, например http://127.0.0.1:8080 или socks5h://127.0.0.1:1080",
        ));
    }

    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Адрес прокси не должен содержать пробелы или управляющие символы",
        ));
    }

    let Some((scheme_raw, rest)) = trimmed.split_once("://") else {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Укажите протокол прокси (http://, https://, socks5:// или socks5h://)",
        ));
    };

    let scheme = scheme_raw.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https" | "socks5" | "socks5h") {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Поддерживаются только прокси http://, https://, socks5:// и socks5h://",
        ));
    }

    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, suffix) = rest.split_at(auth_end);

    if authority.is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Не указан адрес (хост) прокси-сервера",
        ));
    }

    let hostport = if let Some(at_idx) = authority.rfind('@') {
        let userinfo = &authority[..at_idx];
        let host = &authority[at_idx + 1..];
        if userinfo.is_empty() {
            return Err(AppError::new(
                ErrorCode::InvalidSettings,
                "Перед символом @ не указаны логин и пароль",
            ));
        }
        host
    } else {
        authority
    };

    if hostport.is_empty() || hostport.starts_with(':') {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Не указан хост прокси-сервера",
        ));
    }

    // Validate host and optional port via url::Url on the credential-free portion.
    let probe = format!("{scheme}://{hostport}{suffix}");
    let parsed = Url::parse(&probe).map_err(|err| {
        AppError::new(
            ErrorCode::InvalidSettings,
            "Некорректный формат адреса прокси-сервера",
        )
        .with_detail(redact_proxy_url(&err.to_string()))
    })?;

    if parsed.host_str().is_none() {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Не указан хост прокси-сервера",
        ));
    }

    Ok(trimmed.to_string())
}

pub fn redact_proxy_url(raw: &str) -> String {
    let Some((scheme, rest)) = raw.split_once("://") else {
        return raw.to_string();
    };

    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, suffix) = rest.split_at(auth_end);

    if let Some(at_idx) = authority.rfind('@') {
        let host = &authority[at_idx + 1..];
        format!("{scheme}://***:***@{host}{suffix}")
    } else {
        raw.to_string()
    }
}

pub fn redact_proxy_urls_in_text(text: &str) -> String {
    const SCHEMES: [&str; 5] = ["https://", "http://", "socks5h://", "socks5://", "socks4://"];
    let mut out = String::with_capacity(text.len());
    let mut idx = 0;

    while idx < text.len() {
        let slice = &text[idx..];
        let mut next_match: Option<(usize, &str)> = None;

        for scheme in SCHEMES {
            if let Some(pos) = slice.find(scheme) {
                match next_match {
                    None => next_match = Some((pos, scheme)),
                    Some((best_pos, _)) if pos < best_pos => next_match = Some((pos, scheme)),
                    _ => {}
                }
            }
        }

        let Some((rel_pos, _)) = next_match else {
            out.push_str(slice);
            break;
        };

        out.push_str(&slice[..rel_pos]);
        let url_start = idx + rel_pos;
        let remaining = &text[url_start..];
        let url_end_rel = remaining
            .find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '<' | '>' | ')' | ']'))
            .unwrap_or(remaining.len());

        let candidate = &remaining[..url_end_rel];
        out.push_str(&redact_proxy_url(candidate));
        idx = url_start + url_end_rel;
    }

    out
}

pub fn validate_netscape_cookies(content: &str) -> Result<(), AppError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Файл cookies.txt пуст",
        ));
    }

    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "Выбран JSON-файл вместо формата Netscape cookies.txt",
        )
        .with_hint("Экспортируйте cookies в формате Netscape HTTP Cookie File (.txt)"));
    }

    let mut valid_rows = 0usize;

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }

        let effective = if let Some(stripped) = line.strip_prefix("#HttpOnly_") {
            stripped
        } else if line.starts_with('#') {
            continue;
        } else {
            line
        };

        let cols: Vec<&str> = effective.split('\t').collect();
        if cols.len() != 7 {
            continue;
        }

        let domain = cols[0].trim();
        let include_subdomains = cols[1].trim();
        let path = cols[2].trim();
        let secure = cols[3].trim();
        let expires = cols[4].trim();
        let name = cols[5].trim();

        let bool_ok = |v: &str| v.eq_ignore_ascii_case("TRUE") || v.eq_ignore_ascii_case("FALSE");
        let expires_ok = expires.parse::<i64>().is_ok();

        if !domain.is_empty()
            && bool_ok(include_subdomains)
            && !path.is_empty()
            && bool_ok(secure)
            && expires_ok
            && !name.is_empty()
        {
            valid_rows += 1;
        }
    }

    if valid_rows == 0 {
        return Err(AppError::new(
            ErrorCode::InvalidSettings,
            "В файле не найдено ни одной корректной записи формата Netscape cookies.txt",
        )
        .with_hint(
            "Проверьте, что в файле есть строки с 7 колонками, разделёнными табуляцией (домен, TRUE/FALSE, путь, TRUE/FALSE, срок, имя, значение)",
        ));
    }

    Ok(())
}

pub struct SettingsStore;

impl SettingsStore {
    pub fn load(paths: &AppPaths) -> Result<AppSettings, AppError> {
        Self::load_from_path(&paths.settings_file(), &paths.default_downloads_dir)
    }

    pub fn save(paths: &AppPaths, settings: &AppSettings) -> Result<(), AppError> {
        Self::save_to_path(&paths.settings_file(), settings)
    }

    pub fn load_from_path(path: &Path, default_downloads: &Path) -> Result<AppSettings, AppError> {
        if !path.exists() {
            return Ok(AppSettings::default_for_downloads(default_downloads));
        }

        let raw = fs::read_to_string(path).map_err(|err| {
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось прочитать файл настроек",
            )
            .with_detail(err.to_string())
        })?;

        let mut parsed: AppSettings = serde_json::from_str(&raw).map_err(|err| {
            AppError::new(
                ErrorCode::InvalidSettings,
                "Файл настроек повреждён и не может быть прочитан",
            )
            .with_detail(err.to_string())
        })?;

        parsed.max_concurrent_downloads = parsed.max_concurrent_downloads.clamp(1, 4);
        Ok(parsed)
    }

    pub fn save_to_path(path: &Path, settings: &AppSettings) -> Result<(), AppError> {
        if !(1..=4).contains(&settings.max_concurrent_downloads) {
            return Err(AppError::new(
                ErrorCode::InvalidSettings,
                "Число одновременных загрузок должно быть от 1 до 4",
            ));
        }

        let mut normalized = settings.clone();
        if normalized.proxy_mode == ProxyMode::Custom {
            let valid_proxy = validate_proxy_url(normalized.proxy_url.as_deref().unwrap_or(""))?;
            normalized.proxy_url = Some(valid_proxy);
        } else if let Some(ref url) = normalized.proxy_url {
            let trimmed = url.trim().to_string();
            normalized.proxy_url = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
        }

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                AppError::new(
                    ErrorCode::DiskError,
                    "Не удалось создать каталог для сохранения настроек",
                )
                .with_detail(err.to_string())
            })?;
        }

        let serialized = serde_json::to_string_pretty(&normalized).map_err(|err| {
            AppError::new(
                ErrorCode::Internal,
                "Не удалось подготовить настройки к сохранению",
            )
            .with_detail(err.to_string())
        })?;

        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, serialized).map_err(|err| {
            let _ = fs::remove_file(&tmp_path);
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось записать временный файл настроек",
            )
            .with_detail(err.to_string())
        })?;

        fs::rename(&tmp_path, path).map_err(|err| {
            let _ = fs::remove_file(&tmp_path);
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось сохранить файл настроек",
            )
            .with_detail(err.to_string())
        })?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use tempfile::TempDir;

    #[test]
    fn test_validate_proxy_accepts_http_and_socks5() {
        assert_eq!(
            validate_proxy_url("  http://user:pass@127.0.0.1:8080  ").unwrap(),
            "http://user:pass@127.0.0.1:8080"
        );
        assert_eq!(
            validate_proxy_url("http://user:p%40ss@127.0.0.1:8080").unwrap(),
            "http://user:p%40ss@127.0.0.1:8080"
        );
        assert_eq!(
            validate_proxy_url("http://user:p@ss@127.0.0.1:8080").unwrap(),
            "http://user:p@ss@127.0.0.1:8080"
        );
        assert_eq!(
            validate_proxy_url("socks5h://127.0.0.1:1080").unwrap(),
            "socks5h://127.0.0.1:1080"
        );
        assert_eq!(
            validate_proxy_url("socks5://my.proxy.local:1080").unwrap(),
            "socks5://my.proxy.local:1080"
        );
    }

    #[test]
    fn test_validate_proxy_rejects_ftp_or_missing_host() {
        let ftp = validate_proxy_url("ftp://127.0.0.1:21").unwrap_err();
        assert_eq!(ftp.code, ErrorCode::InvalidSettings);

        let missing_host = validate_proxy_url("http://:8080").unwrap_err();
        assert_eq!(missing_host.code, ErrorCode::InvalidSettings);

        let empty = validate_proxy_url("   ").unwrap_err();
        assert_eq!(empty.code, ErrorCode::InvalidSettings);

        let bad_port = validate_proxy_url("http://127.0.0.1:99999").unwrap_err();
        assert_eq!(bad_port.code, ErrorCode::InvalidSettings);
    }

    #[test]
    fn test_redact_proxy_masks_credentials_preserving_scheme_and_host() {
        assert_eq!(
            redact_proxy_url("http://user:secret@1.2.3.4:8080"),
            "http://***:***@1.2.3.4:8080"
        );
        assert_eq!(
            redact_proxy_url("socks5://alice:p@ss@word@proxy.example:1080"),
            "socks5://***:***@proxy.example:1080"
        );
        assert_eq!(
            redact_proxy_url("http://127.0.0.1:8080"),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            redact_proxy_url("https://example.com/@channel"),
            "https://example.com/@channel"
        );
    }

    #[test]
    fn test_redact_proxy_urls_in_text_masks_embedded_credentials() {
        let log = "ProxyError: tunnel to 'http://alice:p@ss!@10.0.0.5:8080' failed after 30s";
        assert_eq!(
            redact_proxy_urls_in_text(log),
            "ProxyError: tunnel to 'http://***:***@10.0.0.5:8080' failed after 30s"
        );
    }

    #[test]
    fn test_validate_netscape_cookies_rejects_json_or_empty_and_accepts_valid_lines() {
        assert!(validate_netscape_cookies("").is_err());
        assert!(validate_netscape_cookies("# Netscape HTTP Cookie File\n").is_err());
        assert!(validate_netscape_cookies(r#"[{"name":"SID","value":"123"}]"#).is_err());

        let valid = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tabc123\n";
        assert!(validate_netscape_cookies(valid).is_ok());

        let valid_httponly = "#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1893456000\tHSID\txyz\n";
        assert!(validate_netscape_cookies(valid_httponly).is_ok());
    }

    #[test]
    fn test_settings_roundtrip_persists_to_temp_dir() {
        let dir = TempDir::new().unwrap();
        let settings_path = dir.path().join("settings.json");
        let default_dl = dir.path().join("Downloads");

        let loaded_default = SettingsStore::load_from_path(&settings_path, &default_dl).unwrap();
        assert_eq!(loaded_default.download_dir, default_dl);
        assert_eq!(loaded_default.proxy_mode, ProxyMode::Direct);
        assert_eq!(loaded_default.max_concurrent_downloads, 2);

        let updated = AppSettings {
            download_dir: dir.path().join("CustomVideos"),
            proxy_mode: ProxyMode::Custom,
            proxy_url: Some("socks5h://user:pass@127.0.0.1:1080".to_string()),
            cookie_mode: CookieMode::Browser,
            cookie_browser: BrowserKind::Firefox,
            max_concurrent_downloads: 3,
            compatible_mp4_default: false,
        };

        SettingsStore::save_to_path(&settings_path, &updated).unwrap();
        let reloaded = SettingsStore::load_from_path(&settings_path, &default_dl).unwrap();
        assert_eq!(reloaded, updated);
        assert!(!dir.path().join("settings.json.tmp").exists());
    }
}
