use crate::error::{AppError, ErrorCode};
use crate::queue::{JobStatus, QueueJobSnapshot};
use crate::ytdlp_cmd::OutputMode;
use rusqlite::{params, params_from_iter, types::Value, Connection};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub url: String,
    pub title: String,
    pub extractor: String,
    pub thumbnail_url: Option<String>,
    pub mode: OutputMode,
    pub quality_label: String,
    pub clip_range: Option<String>,
    pub file_path: Option<PathBuf>,
    pub file_exists: bool,
    pub file_size_bytes: Option<u64>,
    pub duration_sec: Option<u64>,
    pub status: JobStatus,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

impl HistoryEntry {
    pub fn from_snapshot(snap: &QueueJobSnapshot) -> Self {
        let file_exists = snap.file_path.as_ref().is_some_and(|p| p.is_file());
        Self {
            id: snap.id.clone(),
            url: snap.url.clone(),
            title: snap.title.clone(),
            extractor: snap.extractor.clone(),
            thumbnail_url: snap.thumbnail_url.clone(),
            mode: snap.mode,
            quality_label: snap.quality_label.clone(),
            clip_range: snap.clip_range.clone(),
            file_path: snap.file_path.clone(),
            file_exists,
            file_size_bytes: snap.file_size_bytes,
            duration_sec: snap.duration_sec,
            status: snap.status,
            error_message: snap.error.as_ref().map(|e| e.message.clone()),
            created_at: snap.created_at,
            finished_at: snap.finished_at,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryQuery {
    pub search: Option<String>,
    pub extractor: Option<String>,
    pub status: Option<JobStatus>,
    pub limit: usize,
    pub offset: usize,
}

fn mode_to_str(mode: OutputMode) -> &'static str {
    match mode {
        OutputMode::VideoMp4 => "video_mp4",
        OutputMode::AudioMp3 => "audio_mp3",
        OutputMode::AudioM4a => "audio_m4a",
    }
}

fn str_to_mode(raw: &str) -> OutputMode {
    match raw {
        "audio_mp3" => OutputMode::AudioMp3,
        "audio_m4a" => OutputMode::AudioM4a,
        _ => OutputMode::VideoMp4,
    }
}

fn status_to_str(status: JobStatus) -> &'static str {
    match status {
        JobStatus::Queued => "queued",
        JobStatus::Downloading => "downloading",
        JobStatus::Postprocessing => "postprocessing",
        JobStatus::Completed => "completed",
        JobStatus::Failed => "failed",
        JobStatus::Cancelled => "cancelled",
    }
}

fn str_to_status(raw: &str) -> JobStatus {
    match raw {
        "queued" => JobStatus::Queued,
        "downloading" => JobStatus::Downloading,
        "postprocessing" => JobStatus::Postprocessing,
        "completed" => JobStatus::Completed,
        "cancelled" => JobStatus::Cancelled,
        _ => JobStatus::Failed,
    }
}

fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Clone)]
pub struct HistoryStore {
    conn: Arc<Mutex<Connection>>,
}

impl HistoryStore {
    pub fn open(db_path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                AppError::new(
                    ErrorCode::DiskError,
                    "Не удалось создать папку для базы данных истории",
                )
                .with_detail(err.to_string())
            })?;
        }

        let conn = Connection::open(db_path).map_err(|err| {
            AppError::new(ErrorCode::DiskError, "Не удалось открыть базу данных истории")
                .with_detail(err.to_string())
        })?;

        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA busy_timeout = 5000;
            CREATE TABLE IF NOT EXISTS downloads (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                title TEXT NOT NULL,
                extractor TEXT NOT NULL,
                thumbnail_url TEXT,
                mode TEXT NOT NULL,
                quality_label TEXT NOT NULL,
                clip_range TEXT,
                file_path TEXT,
                file_size_bytes INTEGER,
                duration_sec INTEGER,
                status TEXT NOT NULL,
                error_message TEXT,
                search_text TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                finished_at INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_downloads_created_at
                ON downloads (created_at DESC);
            ",
        )
        .map_err(|err| {
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось инициализировать таблицы истории загрузок",
            )
            .with_detail(err.to_string())
        })?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn insert_or_update(&self, entry: &HistoryEntry) -> Result<(), AppError> {
        let conn = self.conn.lock().map_err(|_| {
            AppError::new(ErrorCode::Internal, "Ошибка блокировки базы истории")
        })?;

        let search_text = format!(
            "{} {}",
            entry.title.to_lowercase(),
            entry.url.to_lowercase()
        );
        let file_path_str = entry
            .file_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());

        conn.execute(
            "
            INSERT INTO downloads (
                id, url, title, extractor, thumbnail_url, mode, quality_label,
                clip_range, file_path, file_size_bytes, duration_sec, status,
                error_message, search_text, created_at, finished_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
            ON CONFLICT(id) DO UPDATE SET
                url = excluded.url,
                title = excluded.title,
                extractor = excluded.extractor,
                thumbnail_url = excluded.thumbnail_url,
                mode = excluded.mode,
                quality_label = excluded.quality_label,
                clip_range = excluded.clip_range,
                file_path = excluded.file_path,
                file_size_bytes = excluded.file_size_bytes,
                duration_sec = excluded.duration_sec,
                status = excluded.status,
                error_message = excluded.error_message,
                search_text = excluded.search_text,
                created_at = excluded.created_at,
                finished_at = excluded.finished_at
            ",
            params![
                entry.id,
                entry.url,
                entry.title,
                entry.extractor,
                entry.thumbnail_url,
                mode_to_str(entry.mode),
                entry.quality_label,
                entry.clip_range,
                file_path_str,
                entry.file_size_bytes.map(|v| v as i64),
                entry.duration_sec.map(|v| v as i64),
                status_to_str(entry.status),
                entry.error_message,
                search_text,
                entry.created_at,
                entry.finished_at,
            ],
        )
        .map_err(|err| {
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось сохранить запись в историю загрузок",
            )
            .with_detail(err.to_string())
        })?;

        Ok(())
    }

    pub fn query(&self, query: &HistoryQuery) -> Result<Vec<HistoryEntry>, AppError> {
        let conn = self.conn.lock().map_err(|_| {
            AppError::new(ErrorCode::Internal, "Ошибка блокировки базы истории")
        })?;

        let mut conditions: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();

        if let Some(search) = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let needle = format!("%{}%", escape_like_pattern(&search.to_lowercase()));
            conditions.push(format!("search_text LIKE ?{} ESCAPE '\\'", values.len() + 1));
            values.push(Value::Text(needle));
        }

        if let Some(extractor) = query
            .extractor
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            conditions.push(format!("extractor = ?{}", values.len() + 1));
            values.push(Value::Text(extractor.to_string()));
        }

        if let Some(status) = query.status {
            conditions.push(format!("status = ?{}", values.len() + 1));
            values.push(Value::Text(status_to_str(status).to_string()));
        }

        let where_sql = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        let limit = if query.limit == 0 { 200 } else { query.limit };
        let limit_idx = values.len() + 1;
        let offset_idx = values.len() + 2;
        values.push(Value::Integer(limit as i64));
        values.push(Value::Integer(query.offset as i64));

        let sql = format!(
            "
            SELECT id, url, title, extractor, thumbnail_url, mode, quality_label,
                   clip_range, file_path, file_size_bytes, duration_sec, status,
                   error_message, created_at, finished_at
            FROM downloads
            {where_sql}
            ORDER BY created_at DESC, rowid DESC
            LIMIT ?{limit_idx} OFFSET ?{offset_idx}
            "
        );

        let mut stmt = conn.prepare(&sql).map_err(|err| {
            AppError::new(
                ErrorCode::DiskError,
                "Ошибка подготовки запроса к истории загрузок",
            )
            .with_detail(err.to_string())
        })?;

        let rows = stmt
            .query_map(params_from_iter(values.iter()), |row| {
                let mode_str: String = row.get(5)?;
                let status_str: String = row.get(11)?;
                let file_path_str: Option<String> = row.get(8)?;
                let file_path = file_path_str.map(PathBuf::from);
                let file_exists = file_path.as_ref().is_some_and(|p| p.is_file());
                let file_size_i64: Option<i64> = row.get(9)?;
                let duration_i64: Option<i64> = row.get(10)?;

                Ok(HistoryEntry {
                    id: row.get(0)?,
                    url: row.get(1)?,
                    title: row.get(2)?,
                    extractor: row.get(3)?,
                    thumbnail_url: row.get(4)?,
                    mode: str_to_mode(&mode_str),
                    quality_label: row.get(6)?,
                    clip_range: row.get(7)?,
                    file_path,
                    file_exists,
                    file_size_bytes: file_size_i64.map(|v| v.max(0) as u64),
                    duration_sec: duration_i64.map(|v| v.max(0) as u64),
                    status: str_to_status(&status_str),
                    error_message: row.get(12)?,
                    created_at: row.get(13)?,
                    finished_at: row.get(14)?,
                })
            })
            .map_err(|err| {
                AppError::new(ErrorCode::DiskError, "Ошибка чтения истории загрузок")
                    .with_detail(err.to_string())
            })?;

        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(|err| {
                AppError::new(ErrorCode::DiskError, "Ошибка обработки записи истории")
                    .with_detail(err.to_string())
            })?);
        }

        Ok(results)
    }

    pub fn list_extractors(&self) -> Result<Vec<String>, AppError> {
        let conn = self.conn.lock().map_err(|_| {
            AppError::new(ErrorCode::Internal, "Ошибка блокировки базы истории")
        })?;

        let mut stmt = conn
            .prepare("SELECT DISTINCT extractor FROM downloads ORDER BY extractor COLLATE NOCASE ASC")
            .map_err(|err| {
                AppError::new(ErrorCode::DiskError, "Ошибка чтения списка платформ")
                    .with_detail(err.to_string())
            })?;

        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| {
                AppError::new(ErrorCode::DiskError, "Ошибка чтения списка платформ")
                    .with_detail(err.to_string())
            })?;

        let mut out = Vec::new();
        for item in rows {
            if let Ok(val) = item {
                out.push(val);
            }
        }
        Ok(out)
    }

    pub fn delete_entry(&self, id: &str, delete_file: bool) -> Result<(), AppError> {
        let file_to_delete: Option<PathBuf> = {
            let conn = self.conn.lock().map_err(|_| {
                AppError::new(ErrorCode::Internal, "Ошибка блокировки базы истории")
            })?;

            let existing_path: Option<String> = conn
                .query_row(
                    "SELECT file_path FROM downloads WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .ok()
                .flatten();

            conn.execute("DELETE FROM downloads WHERE id = ?1", params![id])
                .map_err(|err| {
                    AppError::new(ErrorCode::DiskError, "Не удалось удалить запись из истории")
                        .with_detail(err.to_string())
                })?;

            if delete_file {
                existing_path.map(PathBuf::from)
            } else {
                None
            }
        };

        if let Some(path) = file_to_delete {
            if path.is_file() {
                fs::remove_file(&path).map_err(|err| {
                    AppError::new(
                        ErrorCode::DiskError,
                        "Запись удалена из списка, но файл на диске удалить не удалось",
                    )
                    .with_detail(err.to_string())
                })?;
            }
        }

        Ok(())
    }

    pub fn clear(&self, delete_files: bool) -> Result<(), AppError> {
        let files_to_delete: Vec<PathBuf> = {
            let conn = self.conn.lock().map_err(|_| {
                AppError::new(ErrorCode::Internal, "Ошибка блокировки базы истории")
            })?;

            let mut paths = Vec::new();
            if delete_files {
                if let Ok(mut stmt) =
                    conn.prepare("SELECT file_path FROM downloads WHERE file_path IS NOT NULL")
                {
                    if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
                        for p in rows.flatten() {
                            paths.push(PathBuf::from(p));
                        }
                    }
                }
            }

            conn.execute("DELETE FROM downloads", []).map_err(|err| {
                AppError::new(ErrorCode::DiskError, "Не удалось очистить историю загрузок")
                    .with_detail(err.to_string())
            })?;

            paths
        };

        for path in files_to_delete {
            if path.is_file() {
                let _ = fs::remove_file(path);
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn sample_entry(
        id: &str,
        title: &str,
        extractor: &str,
        status: JobStatus,
        file_path: Option<PathBuf>,
        created_at: i64,
    ) -> HistoryEntry {
        HistoryEntry {
            id: id.to_string(),
            url: format!("https://example.com/{id}"),
            title: title.to_string(),
            extractor: extractor.to_string(),
            thumbnail_url: None,
            mode: OutputMode::VideoMp4,
            quality_label: "1080p".to_string(),
            clip_range: None,
            file_path,
            file_exists: false,
            file_size_bytes: Some(1024),
            duration_sec: Some(60),
            status,
            error_message: None,
            created_at,
            finished_at: Some(created_at + 10),
        }
    }

    #[test]
    fn test_history_store_inserts_and_filters_by_search_extractor_and_status() {
        let dir = TempDir::new().unwrap();
        let store = HistoryStore::open(&dir.path().join("history.db")).unwrap();

        let f1 = dir.path().join("v1.mp4");
        fs::write(&f1, b"video").unwrap();

        store
            .insert_or_update(&sample_entry(
                "1",
                "Обзор Rust и Tauri",
                "YouTube",
                JobStatus::Completed,
                Some(f1),
                100,
            ))
            .unwrap();
        store
            .insert_or_update(&sample_entry(
                "2",
                "Танец TikTok",
                "TikTok",
                JobStatus::Failed,
                None,
                200,
            ))
            .unwrap();

        let all = store
            .query(&HistoryQuery {
                limit: 50,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "2");

        let cyrillic_search = store
            .query(&HistoryQuery {
                search: Some("обзор".to_string()),
                limit: 50,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(cyrillic_search.len(), 1);
        assert_eq!(cyrillic_search[0].id, "1");

        let by_extractor_and_status = store
            .query(&HistoryQuery {
                extractor: Some("TikTok".to_string()),
                status: Some(JobStatus::Failed),
                limit: 50,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(by_extractor_and_status.len(), 1);
        assert_eq!(by_extractor_and_status[0].id, "2");
    }

    #[test]
    fn test_history_query_reports_file_exists_false_when_missing_on_disk() {
        let dir = TempDir::new().unwrap();
        let store = HistoryStore::open(&dir.path().join("history.db")).unwrap();
        let temp_file = dir.path().join("clip.mp4");
        fs::write(&temp_file, b"abc").unwrap();

        store
            .insert_or_update(&sample_entry(
                "1",
                "Clip",
                "YouTube",
                JobStatus::Completed,
                Some(temp_file.clone()),
                100,
            ))
            .unwrap();

        let first = store
            .query(&HistoryQuery {
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert!(first[0].file_exists);

        fs::remove_file(&temp_file).unwrap();
        let second = store
            .query(&HistoryQuery {
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert!(!second[0].file_exists);
    }

    #[test]
    fn test_delete_entry_respects_delete_file_flag() {
        let dir = TempDir::new().unwrap();
        let store = HistoryStore::open(&dir.path().join("history.db")).unwrap();

        let keep_file = dir.path().join("keep.mp4");
        let remove_file = dir.path().join("remove.mp4");
        fs::write(&keep_file, b"keep").unwrap();
        fs::write(&remove_file, b"remove").unwrap();

        store
            .insert_or_update(&sample_entry(
                "1",
                "Keep File",
                "YouTube",
                JobStatus::Completed,
                Some(keep_file.clone()),
                100,
            ))
            .unwrap();
        store
            .insert_or_update(&sample_entry(
                "2",
                "Remove File",
                "YouTube",
                JobStatus::Completed,
                Some(remove_file.clone()),
                200,
            ))
            .unwrap();

        store.delete_entry("1", false).unwrap();
        assert!(keep_file.exists());

        store.delete_entry("2", true).unwrap();
        assert!(!remove_file.exists());

        let remaining = store
            .query(&HistoryQuery {
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert!(remaining.is_empty());
    }
}
