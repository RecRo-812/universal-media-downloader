use crate::settings::redact_proxy_urls_in_text;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    MissingComponents,
    BotCheck,
    NetworkTls,
    Unavailable,
    LiveStream,
    PlaylistUnsupported,
    InvalidClipRange,
    DiskError,
    InvalidUrl,
    InvalidSettings,
    ActiveDownloads,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub hint: Option<String>,
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
            detail: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{:?}] {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

pub fn classify_ytdlp_stderr(stderr: &str) -> AppError {
    let sanitized = redact_proxy_urls_in_text(stderr);
    let lower = sanitized.to_ascii_lowercase();

    if lower.contains("could not copy")
        && (lower.contains("cookie") || lower.contains("chrome") || lower.contains("edge") || lower.contains("brave"))
        || lower.contains("dpapi")
    {
        return AppError::new(
            ErrorCode::BotCheck,
            "Браузер заблокировал или зашифровал базу cookies",
        )
        .with_hint("Выберите Firefox или импортируйте файл cookies.txt в настройках")
        .with_detail(sanitized);
    }

    if lower.contains("sign in to confirm you're not a bot")
        || lower.contains("sign in to confirm you’re not a bot")
        || lower.contains("cookies are no longer valid")
        || lower.contains("confirm you're not a bot")
    {
        return AppError::new(
            ErrorCode::BotCheck,
            "Сайт запросил проверку на бота",
        )
        .with_hint("Подключите cookies из Firefox или импортируйте свежий файл cookies.txt в настройках")
        .with_detail(sanitized);
    }

    if lower.contains("this live event")
        || lower.contains("is live")
        || lower.contains("is currently live")
        || lower.contains("premieres in")
    {
        return AppError::new(
            ErrorCode::LiveStream,
            "Активные прямые трансляции не поддерживаются — дождитесь окончания эфира",
        )
        .with_detail(sanitized);
    }

    if lower.contains("private video")
        || lower.contains("video unavailable")
        || lower.contains("this video is unavailable")
        || lower.contains("this video is not available")
        || lower.contains("has been removed")
        || lower.contains("sign in to confirm your age")
        || lower.contains("age-restricted")
        || lower.contains("copyright")
        || lower.contains("http error 404")
        || lower.contains("http error 410")
        || lower.contains("account associated with this video has been terminated")
    {
        return AppError::new(
            ErrorCode::Unavailable,
            "Видео недоступно (удалено, приватное или ограничено автором)",
        )
        .with_detail(sanitized);
    }

    if lower.contains("download-sections")
        || lower.contains("invalid section")
        || lower.contains("section end")
    {
        return AppError::new(
            ErrorCode::InvalidClipRange,
            "Некорректный диапазон таймкодов для обрезки",
        )
        .with_hint("Проверьте, что время начала меньше времени конца и не выходит за длину видео")
        .with_detail(sanitized);
    }

    if lower.contains("no space left")
        || lower.contains("permission denied")
        || lower.contains("access is denied")
        || lower.contains("unable to open for writing")
        || lower.contains("winerror 5")
        || lower.contains("winerror 112")
    {
        return AppError::new(
            ErrorCode::DiskError,
            "Недостаточно места или нет прав на запись в выбранную папку",
        )
        .with_hint("Выберите другую папку для сохранения или освободите место на диске")
        .with_detail(sanitized);
    }

    if lower.contains("unexpected_eof")
        || lower.contains("ssl:")
        || lower.contains("tls")
        || lower.contains("connectionreseterror")
        || lower.contains("timed out")
        || lower.contains("proxyerror")
        || lower.contains("unable to connect to proxy")
        || lower.contains("connection refused")
        || lower.contains("failed to resolve")
        || lower.contains("getaddrinfo")
        || lower.contains("winerror 10054")
        || lower.contains("winerror 10060")
        || lower.contains("winerror 10061")
        || lower.contains("http error 403")
        || lower.contains("http error 429")
    {
        return AppError::new(
            ErrorCode::NetworkTls,
            "Сбой сети или блокировка видеосервера",
        )
        .with_hint("Проверьте прокси-подключение и повторите попытку")
        .with_detail(sanitized);
    }

    AppError::new(
        ErrorCode::Internal,
        "Не удалось скачать или обработать видео",
    )
    .with_hint("Раскройте технические подробности ниже или проверьте обновление yt-dlp")
    .with_detail(sanitized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_ytdlp_stderr_maps_bot_tls_unavailable_and_redacts_proxy() {
        let bot = classify_ytdlp_stderr(
            "ERROR: [youtube] abc: Sign in to confirm you're not a bot.",
        );
        assert_eq!(bot.code, ErrorCode::BotCheck);

        let tls = classify_ytdlp_stderr(
            "ERROR: Unable to download webpage: ProxyError('http://alice:s3cr3t@10.0.0.1:8080') UNEXPECTED_EOF",
        );
        assert_eq!(tls.code, ErrorCode::NetworkTls);
        let detail = tls.detail.unwrap_or_default();
        assert!(!detail.contains("s3cr3t"));
        assert!(detail.contains("http://***:***@10.0.0.1:8080"));

        let unavailable = classify_ytdlp_stderr(
            "ERROR: [youtube] xyz: Private video. Sign in if you've been granted access",
        );
        assert_eq!(unavailable.code, ErrorCode::Unavailable);

        let live = classify_ytdlp_stderr("ERROR: This live event will begin in a few moments");
        assert_eq!(live.code, ErrorCode::LiveStream);
    }
}
