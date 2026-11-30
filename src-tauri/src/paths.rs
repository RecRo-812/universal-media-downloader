use crate::error::{AppError, ErrorCode};
use std::fs;
use std::path::PathBuf;

pub const APP_FOLDER_NAME: &str = "youtube-desktop-downloader";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub bin_dir: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub tmp_dir: PathBuf,
    pub default_downloads_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self, AppError> {
        let local_app_data = dirs::data_local_dir().ok_or_else(|| {
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось определить локальный каталог данных пользователя (%LOCALAPPDATA%)",
            )
        })?;

        let app_data = dirs::data_dir().ok_or_else(|| {
            AppError::new(
                ErrorCode::DiskError,
                "Не удалось определить каталог настроек пользователя (%APPDATA%)",
            )
        })?;

        let downloads = dirs::download_dir()
            .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
            .unwrap_or_else(|| app_data.join(APP_FOLDER_NAME).join("Downloads"));

        Ok(Self::from_roots(local_app_data, app_data, downloads))
    }

    pub fn from_roots(local_app_data: PathBuf, app_data: PathBuf, downloads: PathBuf) -> Self {
        let local_root = local_app_data.join(APP_FOLDER_NAME);
        let data_root = app_data.join(APP_FOLDER_NAME);
        Self {
            bin_dir: local_root.join("bin"),
            log_dir: local_root.join("logs"),
            tmp_dir: local_root.join("tmp"),
            data_dir: data_root,
            default_downloads_dir: downloads,
        }
    }

    pub fn ensure_dirs(&self) -> Result<(), AppError> {
        for dir in [
            &self.bin_dir,
            &self.data_dir,
            &self.log_dir,
            &self.tmp_dir,
            &self.default_downloads_dir,
        ] {
            fs::create_dir_all(dir).map_err(|err| {
                AppError::new(
                    ErrorCode::DiskError,
                    format!("Не удалось создать папку приложения: {}", dir.display()),
                )
                .with_detail(err.to_string())
            })?;
        }
        Ok(())
    }

    pub fn ytdlp_exe(&self) -> PathBuf {
        self.bin_dir.join("yt-dlp.exe")
    }

    pub fn ffmpeg_exe(&self) -> PathBuf {
        self.bin_dir.join("ffmpeg.exe")
    }

    pub fn ffprobe_exe(&self) -> PathBuf {
        self.bin_dir.join("ffprobe.exe")
    }

    pub fn deno_exe(&self) -> PathBuf {
        self.bin_dir.join("deno.exe")
    }

    pub fn versions_file(&self) -> PathBuf {
        self.bin_dir.join("versions.json")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    pub fn history_db(&self) -> PathBuf {
        self.data_dir.join("history.db")
    }

    pub fn imported_cookies_file(&self) -> PathBuf {
        self.data_dir.join("cookies.txt")
    }

    pub fn job_temp_dir(&self, job_id: &str) -> PathBuf {
        self.tmp_dir.join(job_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_paths_from_roots_builds_expected_windows_layout() {
        let paths = AppPaths::from_roots(
            PathBuf::from("C:/Users/Test/AppData/Local"),
            PathBuf::from("C:/Users/Test/AppData/Roaming"),
            PathBuf::from("C:/Users/Test/Downloads"),
        );

        assert_eq!(
            paths.bin_dir,
            PathBuf::from("C:/Users/Test/AppData/Local")
                .join(APP_FOLDER_NAME)
                .join("bin")
        );
        assert_eq!(
            paths.log_dir,
            PathBuf::from("C:/Users/Test/AppData/Local")
                .join(APP_FOLDER_NAME)
                .join("logs")
        );
        assert_eq!(
            paths.tmp_dir,
            PathBuf::from("C:/Users/Test/AppData/Local")
                .join(APP_FOLDER_NAME)
                .join("tmp")
        );
        assert_eq!(
            paths.data_dir,
            PathBuf::from("C:/Users/Test/AppData/Roaming").join(APP_FOLDER_NAME)
        );
        assert_eq!(paths.ytdlp_exe(), paths.bin_dir.join("yt-dlp.exe"));
        assert_eq!(paths.ffmpeg_exe(), paths.bin_dir.join("ffmpeg.exe"));
        assert_eq!(paths.ffprobe_exe(), paths.bin_dir.join("ffprobe.exe"));
        assert_eq!(paths.deno_exe(), paths.bin_dir.join("deno.exe"));
        assert_eq!(paths.versions_file(), paths.bin_dir.join("versions.json"));
        assert_eq!(paths.settings_file(), paths.data_dir.join("settings.json"));
        assert_eq!(paths.history_db(), paths.data_dir.join("history.db"));
        assert_eq!(
            paths.imported_cookies_file(),
            paths.data_dir.join("cookies.txt")
        );
        assert_eq!(paths.job_temp_dir("job-1"), paths.tmp_dir.join("job-1"));
    }
}
