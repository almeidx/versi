use std::path::PathBuf;

use thiserror::Error;

pub const APP_ID: &str = "dev.almeidx.versi";
pub const DESKTOP_ENTRY_FILENAME: &str = "dev.almeidx.versi.desktop";
const LAUNCHAGENT_PLIST_FILENAME: &str = "dev.almeidx.versi.plist";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AppPathsError {
    #[error("Could not determine config directory")]
    ConfigDirUnavailable,
    #[error("Could not determine cache directory")]
    CacheDirUnavailable,
    #[error("Could not determine data directory")]
    DataDirUnavailable,
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
    /// The file that makes the system start Versi at login.
    pub login_entry: PathBuf,
}

impl AppPaths {
    /// Build application paths for the current platform.
    ///
    /// # Errors
    /// Returns an error when a required base directory cannot be determined.
    pub fn new() -> Result<Self, AppPathsError> {
        let user_config = dirs::config_dir().ok_or(AppPathsError::ConfigDirUnavailable)?;
        let login_entry = if cfg!(target_os = "macos") {
            dirs::home_dir()
                .ok_or(AppPathsError::ConfigDirUnavailable)?
                .join("Library/LaunchAgents")
                .join(LAUNCHAGENT_PLIST_FILENAME)
        } else {
            user_config.join("autostart").join(DESKTOP_ENTRY_FILENAME)
        };
        Ok(Self {
            config_dir: user_config.join("versi"),
            cache_dir: dirs::cache_dir()
                .ok_or(AppPathsError::CacheDirUnavailable)?
                .join("versi"),
            data_dir: dirs::data_dir()
                .ok_or(AppPathsError::DataDirUnavailable)?
                .join("versi"),
            login_entry,
        })
    }

    #[must_use]
    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    #[must_use]
    pub fn version_cache_file(&self) -> PathBuf {
        self.cache_dir.join("versions.json")
    }

    #[must_use]
    pub fn log_file(&self) -> PathBuf {
        self.data_dir.join("debug.log")
    }

    #[must_use]
    pub fn instance_lock_file(&self) -> PathBuf {
        self.data_dir.join("instance.lock")
    }

    /// Ensure all application directories exist on disk.
    ///
    /// # Errors
    /// Returns an error if any directory cannot be created.
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.config_dir)?;
        std::fs::create_dir_all(&self.cache_dir)?;
        std::fs::create_dir_all(&self.data_dir)
    }
}
