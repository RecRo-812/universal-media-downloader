use crate::error::{AppError, ErrorCode};
use crate::paths::AppPaths;
use crate::settings::{AppSettings, CookieMode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    VideoMp4,
    AudioMp3,
    AudioM4a,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipRange {
    pub start: String,
    pub end: String,
    pub force_keyframes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoProbeResult {
    pub url: String,
    pub id: String,
    pub title: String,
    pub extractor: String,
    pub channel: Option<String>,
    pub duration_sec: Option<u64>,
    pub thumbnail_url: Option<String>,
    pub is_live: bool,
    pub available_heights: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadJobSpec {
    pub url: String,
    pub output_dir: PathBuf,
    pub mode: OutputMode,
    pub max_height: Option<u32>,
    pub compatible_mp4: bool,
    pub clip: Option<ClipRange>,
}

pub fn validate_http_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidUrl,
            "Вставьте ссылку на видео",
        ));
    }

    if trimmed.starts_with('-') || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(AppError::new(
            ErrorCode::InvalidUrl,
            "Некорректная ссылка: уберите пробелы или лишние символы",
        ));
    }

    let parsed = Url::parse(trimmed).map_err(|err| {
        AppError::new(
            ErrorCode::InvalidUrl,
            "Не удалось распознать ссылку — проверьте, что она начинается с http:// или https://",
        )
        .with_detail(err.to_string())
    })?;

    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::new(
            ErrorCode::InvalidUrl,
            "Поддерживаются только веб-ссылки http:// и https://",
        ));
    }

    Ok(trimmed.to_string())
}

pub fn parse_timecode_to_seconds(raw: &str) -> Result<u64, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidClipRange,
            "Укажите время в формате ММ:СС или ЧЧ:ММ:СС",
        ));
    }

    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return Err(AppError::new(
            ErrorCode::InvalidClipRange,
            format!("Неверный формат времени «{trimmed}» — используйте ММ:СС или ЧЧ:ММ:СС"),
        ));
    }

    let mut nums = Vec::with_capacity(parts.len());
    for part in parts {
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AppError::new(
                ErrorCode::InvalidClipRange,
                format!("Неверный формат времени «{trimmed}» — используйте только цифры и двоеточия"),
            ));
        }
        let val = part.parse::<u64>().map_err(|_| {
            AppError::new(ErrorCode::InvalidClipRange, "Слишком большое значение времени")
        })?;
        nums.push(val);
    }

    match nums.as_slice() {
        [mm, ss] => {
            if *mm >= 60 || *ss >= 60 {
                return Err(AppError::new(
                    ErrorCode::InvalidClipRange,
                    "Минуты и секунды в формате ММ:СС должны быть меньше 60 (для часов используйте ЧЧ:ММ:СС)",
                ));
            }
            Ok(mm * 60 + ss)
        }
        [hh, mm, ss] => {
            if *mm >= 60 || *ss >= 60 {
                return Err(AppError::new(
                    ErrorCode::InvalidClipRange,
                    "Минуты и секунды должны быть меньше 60",
                ));
            }
            Ok(hh * 3600 + mm * 60 + ss)
        }
        _ => unreachable!(),
    }
}

pub fn format_seconds_colon(total_sec: u64) -> String {
    let h = total_sec / 3600;
    let m = (total_sec % 3600) / 60;
    let s = total_sec % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

pub fn format_clip_filename_tag(start_sec: u64, end_sec: Option<u64>) -> String {
    let start_safe = format_seconds_colon(start_sec).replace(':', "-");
    let end_safe = match end_sec {
        Some(end) => format_seconds_colon(end).replace(':', "-"),
        None => "end".to_string(),
    };
    format!("[{start_safe}_{end_safe}]")
}

pub fn format_clip_display_range(clip: &ClipRange) -> Result<String, AppError> {
    let (start_sec, end_sec) = validate_clip_range(clip, None)?;
    let start_str = format_seconds_colon(start_sec);
    let end_str = match end_sec {
        Some(end) => format_seconds_colon(end),
        None => "конец".to_string(),
    };
    Ok(format!("{start_str} - {end_str}"))
}

pub fn validate_clip_range(
    clip: &ClipRange,
    duration_sec: Option<u64>,
) -> Result<(u64, Option<u64>), AppError> {
    let start_sec = parse_timecode_to_seconds(&clip.start)?;
    let end_trimmed = clip.end.trim();

    let end_sec = if end_trimmed.eq_ignore_ascii_case("inf") {
        None
    } else {
        Some(parse_timecode_to_seconds(end_trimmed)?)
    };

    if let Some(end) = end_sec {
        if start_sec >= end {
            return Err(AppError::new(
                ErrorCode::InvalidClipRange,
                "Время начала должно быть меньше времени окончания фрагмента",
            ));
        }
        if let Some(dur) = duration_sec {
            if end > dur {
                return Err(AppError::new(
                    ErrorCode::InvalidClipRange,
                    format!(
                        "Время окончания ({}) больше длительности видео ({})",
                        format_seconds_colon(end),
                        format_seconds_colon(dur)
                    ),
                ));
            }
        }
    } else if let Some(dur) = duration_sec {
        if start_sec >= dur {
            return Err(AppError::new(
                ErrorCode::InvalidClipRange,
                "Время начала фрагмента выходит за длительность видео",
            ));
        }
    }

    Ok((start_sec, end_sec))
}

pub fn parse_probe_json(raw_json: &str, source_url: &str) -> Result<VideoProbeResult, AppError> {
    let val: Value = serde_json::from_str(raw_json).map_err(|err| {
        AppError::new(
            ErrorCode::Internal,
            "Не удалось разобрать сведения о видео от yt-dlp",
        )
        .with_detail(err.to_string())
    })?;

    let type_tag = val.get("_type").and_then(|v| v.as_str()).unwrap_or("");
    let has_entries = val.get("entries").and_then(|v| v.as_array()).is_some();
    let formats_arr = val.get("formats").and_then(|v| v.as_array());
    let has_formats = formats_arr.is_some_and(|arr| !arr.is_empty());

    if type_tag.eq_ignore_ascii_case("playlist") || (has_entries && !has_formats) {
        return Err(AppError::new(
            ErrorCode::PlaylistUnsupported,
            "Обнаружена ссылка на плейлист. В текущей версии поддерживается скачивание отдельных видео — вставьте ссылку на конкретный ролик",
        ));
    }

    let is_live = val
        .get("is_live")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || val
            .get("live_status")
            .and_then(|v| v.as_str())
            .is_some_and(|s| s == "is_live");

    if is_live {
        return Err(AppError::new(
            ErrorCode::LiveStream,
            "Активные прямые трансляции не поддерживаются — дождитесь окончания эфира",
        ));
    }

    let id = val
        .get("id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("video")
        .to_string();

    let title = val
        .get("title")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Без названия")
        .to_string();

    let extractor = ["extractor_key", "extractor"]
        .into_iter()
        .find_map(|k| {
            val.get(k)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("Видео")
        .to_string();

    let channel = ["channel", "uploader", "creator", "uploader_id"]
        .into_iter()
        .find_map(|k| {
            val.get(k)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .map(ToString::to_string);

    let duration_sec = val
        .get("duration")
        .and_then(|v| v.as_f64())
        .filter(|d| d.is_finite() && *d >= 0.0)
        .map(|d| d.round() as u64);

    let thumbnail_url = val
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            val.get("thumbnails")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.last())
                .and_then(|item| item.get("url"))
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
        });

    let mut available_heights: Vec<u32> = Vec::new();
    if let Some(formats) = formats_arr {
        for fmt in formats {
            let vcodec = fmt.get("vcodec").and_then(|v| v.as_str());
            if vcodec == Some("none") {
                continue;
            }
            if let Some(height) = fmt.get("height").and_then(|v| v.as_u64()) {
                if height > 0 && height <= u32::MAX as u64 {
                    available_heights.push(height as u32);
                }
            }
        }
    }
    available_heights.sort_unstable_by(|a, b| b.cmp(a));
    available_heights.dedup();

    Ok(VideoProbeResult {
        url: source_url.to_string(),
        id,
        title,
        extractor,
        channel,
        duration_sec,
        thumbnail_url,
        is_live: false,
        available_heights,
    })
}

fn push_common_ytdlp_args(
    args: &mut Vec<String>,
    paths: &AppPaths,
    settings: &AppSettings,
    require_cookies_file: bool,
) -> Result<(), AppError> {
    args.push("--no-playlist".to_string());
    args.push("--ffmpeg-location".to_string());
    args.push(paths.bin_dir.to_string_lossy().into_owned());
    args.push("--js-runtimes".to_string());
    args.push(format!("deno:{}", paths.deno_exe().display()));
    args.push("--http-chunk-size".to_string());
    args.push("10M".to_string());
    args.push("--socket-timeout".to_string());
    args.push("30".to_string());
    args.push("--retries".to_string());
    args.push("20".to_string());
    args.push("--fragment-retries".to_string());
    args.push("20".to_string());
    args.push("--no-mtime".to_string());
    args.push("--windows-filenames".to_string());

    if let Some(proxy) = settings.effective_proxy() {
        args.push("--proxy".to_string());
        args.push(proxy.to_string());
    }

    match settings.cookie_mode {
        CookieMode::None => {}
        CookieMode::Browser => {
            args.push("--cookies-from-browser".to_string());
            args.push(settings.cookie_browser.as_ytdlp_arg().to_string());
        }
        CookieMode::File => {
            let cookies_path = paths.imported_cookies_file();
            if cookies_path.exists() {
                args.push("--cookies".to_string());
                args.push(cookies_path.to_string_lossy().into_owned());
            } else if require_cookies_file {
                return Err(AppError::new(
                    ErrorCode::InvalidSettings,
                    "Выбран режим cookies.txt, но файл ещё не импортирован",
                )
                .with_hint("Откройте «Настройки» и импортируйте файл cookies.txt"));
            }
        }
    }

    Ok(())
}

pub fn build_probe_args(paths: &AppPaths, settings: &AppSettings, url: &str) -> Vec<String> {
    let mut args = Vec::new();
    let _ = push_common_ytdlp_args(&mut args, paths, settings, false);
    args.push("--dump-single-json".to_string());
    args.push("--skip-download".to_string());
    args.push("--".to_string());
    args.push(url.trim().to_string());
    args
}

pub fn build_download_args(
    paths: &AppPaths,
    settings: &AppSettings,
    spec: &DownloadJobSpec,
) -> Result<Vec<String>, AppError> {
    let safe_url = validate_http_url(&spec.url)?;

    let mut args = Vec::new();
    push_common_ytdlp_args(&mut args, paths, settings, true)?;

    let output_template = if let Some(ref clip) = spec.clip {
        let (start_sec, end_sec) = validate_clip_range(clip, None)?;
        let section = match end_sec {
            Some(end) => format!(
                "*{}-{}",
                format_seconds_colon(start_sec),
                format_seconds_colon(end)
            ),
            None => format!("*{}-inf", format_seconds_colon(start_sec)),
        };
        args.push("--download-sections".to_string());
        args.push(section);

        if clip.force_keyframes {
            args.push("--force-keyframes-at-cuts".to_string());
        }

        let clip_tag = format_clip_filename_tag(start_sec, end_sec);
        format!("%(title).160B [%(id)s] {clip_tag}.%(ext)s")
    } else {
        "%(title).180B [%(id)s].%(ext)s".to_string()
    };

    match spec.mode {
        OutputMode::VideoMp4 => {
            let format_selector = match spec.max_height {
                Some(h) => format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b"),
                None => "bv*+ba/b".to_string(),
            };
            args.push("-f".to_string());
            args.push(format_selector);
            args.push("--merge-output-format".to_string());
            args.push("mp4".to_string());
            if spec.compatible_mp4 {
                args.push("-S".to_string());
                args.push("vcodec:h264,acodec:aac".to_string());
            }
        }
        OutputMode::AudioMp3 => {
            args.push("-f".to_string());
            args.push("ba/b".to_string());
            args.push("-x".to_string());
            args.push("--audio-format".to_string());
            args.push("mp3".to_string());
            args.push("--audio-quality".to_string());
            args.push("0".to_string());
        }
        OutputMode::AudioM4a => {
            args.push("-f".to_string());
            args.push("ba/b".to_string());
            args.push("-x".to_string());
            args.push("--audio-format".to_string());
            args.push("m4a".to_string());
            args.push("--audio-quality".to_string());
            args.push("0".to_string());
        }
    }

    args.push("--paths".to_string());
    args.push(format!("home:{}", spec.output_dir.display()));
    args.push("--output".to_string());
    args.push(output_template);
    args.push("--".to_string());
    args.push(safe_url);

    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::settings::{BrowserKind, CookieMode, ProxyMode};

    fn test_paths() -> AppPaths {
        AppPaths::from_roots(
            PathBuf::from("C:/Users/Test/AppData/Local"),
            PathBuf::from("C:/Users/Test/AppData/Roaming"),
            PathBuf::from("C:/Users/Test/Downloads"),
        )
    }

    fn test_settings() -> AppSettings {
        AppSettings {
            download_dir: PathBuf::from("C:/Users/Test/Downloads"),
            proxy_mode: ProxyMode::Custom,
            proxy_url: Some("http://user:pass@127.0.0.1:8080".to_string()),
            cookie_mode: CookieMode::Browser,
            cookie_browser: BrowserKind::Firefox,
            max_concurrent_downloads: 2,
            compatible_mp4_default: true,
        }
    }

    #[test]
    fn test_parse_probe_json_extracts_universal_metadata_and_sorted_heights() {
        let json = r#"{
            "id": "abc123",
            "title": "Sample Universal Clip",
            "extractor_key": "TikTok",
            "channel": null,
            "uploader": "creator_name",
            "duration": 94.7,
            "thumbnail": "https://cdn.example.com/thumb.jpg",
            "is_live": false,
            "formats": [
                {"format_id": "audio", "vcodec": "none", "acodec": "mp4a", "height": null},
                {"format_id": "360", "vcodec": "avc1", "acodec": "none", "height": 360},
                {"format_id": "1080", "vcodec": "avc1", "acodec": "none", "height": 1080},
                {"format_id": "1080-vp9", "vcodec": "vp9", "acodec": "none", "height": 1080},
                {"format_id": "720", "vcodec": "h264", "acodec": "aac", "height": 720}
            ]
        }"#;

        let parsed = parse_probe_json(json, "https://www.tiktok.com/@creator/video/123").unwrap();
        assert_eq!(parsed.id, "abc123");
        assert_eq!(parsed.title, "Sample Universal Clip");
        assert_eq!(parsed.extractor, "TikTok");
        assert_eq!(parsed.channel.as_deref(), Some("creator_name"));
        assert_eq!(parsed.duration_sec, Some(95));
        assert_eq!(parsed.available_heights, vec![1080, 720, 360]);
    }

    #[test]
    fn test_parse_probe_json_rejects_pure_playlist_with_playlist_unsupported() {
        let playlist_json = r#"{
            "_type": "playlist",
            "id": "PL123",
            "title": "My Playlist",
            "entries": [{"id": "v1"}, {"id": "v2"}]
        }"#;

        let err = parse_probe_json(
            playlist_json,
            "https://www.youtube.com/playlist?list=PL123",
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::PlaylistUnsupported);
    }

    #[test]
    fn test_parse_probe_json_rejects_active_live_stream() {
        let live_json = r#"{
            "id": "live1",
            "title": "Live Now",
            "extractor_key": "Twitch",
            "is_live": true,
            "formats": [{"format_id": "720p", "vcodec": "h264", "height": 720}]
        }"#;

        let err = parse_probe_json(live_json, "https://www.twitch.tv/channel").unwrap_err();
        assert_eq!(err.code, ErrorCode::LiveStream);
    }

    #[test]
    fn test_validate_clip_range_parses_mm_ss_and_hh_mm_ss_and_inf() {
        let mm_ss = ClipRange {
            start: "01:10".to_string(),
            end: "00:02:45".to_string(),
            force_keyframes: false,
        };
        assert_eq!(validate_clip_range(&mm_ss, Some(300)).unwrap(), (70, Some(165)));

        let to_end = ClipRange {
            start: "00:30".to_string(),
            end: "inf".to_string(),
            force_keyframes: true,
        };
        assert_eq!(validate_clip_range(&to_end, Some(120)).unwrap(), (30, None));
    }

    #[test]
    fn test_validate_clip_range_rejects_start_ge_end_or_beyond_duration() {
        let equal = ClipRange {
            start: "01:00".to_string(),
            end: "01:00".to_string(),
            force_keyframes: false,
        };
        assert_eq!(
            validate_clip_range(&equal, Some(200)).unwrap_err().code,
            ErrorCode::InvalidClipRange
        );

        let beyond = ClipRange {
            start: "00:10".to_string(),
            end: "03:00".to_string(),
            force_keyframes: false,
        };
        assert_eq!(
            validate_clip_range(&beyond, Some(100)).unwrap_err().code,
            ErrorCode::InvalidClipRange
        );

        let bad_secs = ClipRange {
            start: "00:75".to_string(),
            end: "02:00".to_string(),
            force_keyframes: false,
        };
        assert_eq!(
            validate_clip_range(&bad_secs, Some(200)).unwrap_err().code,
            ErrorCode::InvalidClipRange
        );
    }

    #[test]
    fn test_build_download_args_includes_clip_section_sanitized_filename_and_resilience_flags() {
        let paths = test_paths();
        let settings = test_settings();
        let spec = DownloadJobSpec {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            output_dir: PathBuf::from("C:/Users/Test/Downloads"),
            mode: OutputMode::VideoMp4,
            max_height: Some(1080),
            compatible_mp4: false,
            clip: Some(ClipRange {
                start: "01:10".to_string(),
                end: "00:02:45".to_string(),
                force_keyframes: true,
            }),
        };

        let args = build_download_args(&paths, &settings, &spec).unwrap();
        let joined = args.join(" ");

        assert!(args.windows(2).any(|w| w == ["--download-sections", "*00:01:10-00:02:45"]));
        assert!(args.contains(&"--force-keyframes-at-cuts".to_string()));
        assert!(args.contains(&"--windows-filenames".to_string()));
        assert!(args.windows(2).any(|w| w == ["--http-chunk-size", "10M"]));
        assert!(args.windows(2).any(|w| w == ["--socket-timeout", "30"]));
        assert!(args.windows(2).any(|w| w == ["--retries", "20"]));
        assert!(args.windows(2).any(|w| w == ["--fragment-retries", "20"]));
        assert!(args.contains(&"--no-mtime".to_string()));
        assert!(args.contains(&"--no-playlist".to_string()));
        assert!(joined.contains("--js-runtimes deno:"));
        assert!(joined.contains("--ffmpeg-location"));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--output" && w[1].contains("[00-01-10_00-02-45]")));
    }

    #[test]
    fn test_build_download_args_compatible_mp4_sets_h264_aac_sort_and_audio_mp3_sets_extract_audio()
    {
        let paths = test_paths();
        let settings = test_settings();

        let video_spec = DownloadJobSpec {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            output_dir: PathBuf::from("C:/Users/Test/Downloads"),
            mode: OutputMode::VideoMp4,
            max_height: Some(720),
            compatible_mp4: true,
            clip: None,
        };
        let video_args = build_download_args(&paths, &settings, &video_spec).unwrap();
        assert!(video_args.windows(2).any(|w| w == ["-S", "vcodec:h264,acodec:aac"]));
        assert!(video_args
            .windows(2)
            .any(|w| w == ["--merge-output-format", "mp4"]));

        let audio_spec = DownloadJobSpec {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            output_dir: PathBuf::from("C:/Users/Test/Downloads"),
            mode: OutputMode::AudioMp3,
            max_height: None,
            compatible_mp4: false,
            clip: None,
        };
        let audio_args = build_download_args(&paths, &settings, &audio_spec).unwrap();
        assert!(audio_args.contains(&"-x".to_string()));
        assert!(audio_args
            .windows(2)
            .any(|w| w == ["--audio-format", "mp3"]));
    }

    #[test]
    fn test_validate_http_url_rejects_flag_injection_and_non_http() {
        assert_eq!(validate_http_url("--exec calc.exe").unwrap_err().code, ErrorCode::InvalidUrl);
        assert_eq!(validate_http_url("file:///C:/Windows/System32").unwrap_err().code, ErrorCode::InvalidUrl);
        assert!(validate_http_url("https://youtu.be/dQw4w9WgXcQ").is_ok());
    }
}
