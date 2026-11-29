use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use versi_platform::AppPaths;

use crate::backend_kind::BackendKind;
use crate::fs_utils::quarantine_invalid_file;

/// User preferences. Every field has a default, and unknown fields are ignored, so files
/// written by older or newer releases keep loading.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeSetting,
    pub tray_behavior: TrayBehavior,
    pub start_minimized: bool,
    pub launch_at_login: bool,

    #[serde(
        deserialize_with = "deserialize_backend_shell_options",
        serialize_with = "serialize_backend_shell_options"
    )]
    pub backend_shell_options: HashMap<BackendKind, ShellOptions>,

    /// Pre-multi-backend location of the fnm shell options; migrated on load.
    #[serde(skip_serializing)]
    shell_options: Option<ShellOptions>,

    #[serde(deserialize_with = "deserialize_preferred_backend")]
    pub preferred_backend: Option<BackendKind>,

    pub debug_logging: bool,
    pub app_update_behavior: AppUpdateBehavior,
    pub window_geometry: Option<WindowGeometry>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellOptions {
    pub use_on_cd: bool,
    pub resolve_engines: bool,
    pub corepack_enabled: bool,
}

impl Default for ShellOptions {
    fn default() -> Self {
        Self {
            use_on_cd: true,
            resolve_engines: false,
            corepack_enabled: false,
        }
    }
}

fn deserialize_backend_shell_options<'de, D>(
    deserializer: D,
) -> Result<HashMap<BackendKind, ShellOptions>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = HashMap::<String, ShellOptions>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .filter_map(|(name, options)| BackendKind::from_name(&name).map(|kind| (kind, options)))
        .collect())
}

/// Settings written by older releases may name a backend that no longer
/// exists; treat it as unset instead of rejecting the whole file.
fn deserialize_preferred_backend<'de, D>(deserializer: D) -> Result<Option<BackendKind>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(raw.as_deref().and_then(BackendKind::from_name))
}

fn serialize_backend_shell_options<S>(
    map: &HashMap<BackendKind, ShellOptions>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    let raw: HashMap<&str, &ShellOptions> = map
        .iter()
        .map(|(kind, options)| (kind.as_str(), options))
        .collect();
    raw.serialize(serializer)
}

impl AppSettings {
    pub fn load() -> Self {
        let Ok(paths) = AppPaths::new() else {
            return Self::default();
        };
        Self::load_from_path(&paths.settings_file())
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let paths = AppPaths::new().map_err(std::io::Error::other)?;
        paths.ensure_dirs()?;

        self.save_to_path(&paths.settings_file())
    }

    pub fn shell_options_for(&self, backend: BackendKind) -> ShellOptions {
        self.backend_shell_options
            .get(&backend)
            .copied()
            .unwrap_or_default()
    }

    pub fn shell_options_for_mut(&mut self, backend: BackendKind) -> &mut ShellOptions {
        self.backend_shell_options.entry(backend).or_default()
    }

    fn load_from_path(settings_path: &Path) -> Self {
        let mut settings: Self = if settings_path.exists() {
            match std::fs::read_to_string(settings_path) {
                Ok(content) => match serde_json::from_str(&content) {
                    Ok(settings) => settings,
                    Err(error) => {
                        warn_settings_io(&format!(
                            "Failed to parse settings file at {}: {error}",
                            settings_path.display()
                        ));
                        quarantine_invalid_file(settings_path);
                        Self::default()
                    }
                },
                Err(error) => {
                    warn_settings_io(&format!(
                        "Failed to read settings file at {}: {error}",
                        settings_path.display()
                    ));
                    Self::default()
                }
            }
        } else {
            Self::default()
        };

        if let Some(legacy) = settings.shell_options.take()
            && settings.backend_shell_options.is_empty()
        {
            settings
                .backend_shell_options
                .insert(BackendKind::Fnm, legacy);
        }

        settings
    }

    fn save_to_path(&self, settings_path: &Path) -> Result<(), std::io::Error> {
        let content = serde_json::to_vec_pretty(self)?;
        #[cfg(unix)]
        let parent = settings_path.parent().ok_or_else(|| {
            std::io::Error::other("settings path does not have a parent directory")
        })?;
        let temp_path = temp_settings_path(settings_path);

        {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&temp_path)?;
            file.write_all(&content)?;
            file.sync_all()?;
        }

        if let Err(error) = std::fs::rename(&temp_path, settings_path) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(error);
        }

        #[cfg(unix)]
        if let Ok(dir_handle) = std::fs::File::open(parent) {
            let _ = dir_handle.sync_all();
        }

        Ok(())
    }
}

fn warn_settings_io(message: &str) {
    eprintln!("Versi settings warning: {message}");
    log::warn!("{message}");
}

fn temp_settings_path(settings_path: &Path) -> PathBuf {
    use std::time::{SystemTime, UNIX_EPOCH};

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let file_name = settings_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("settings.json");
    settings_path.with_file_name(format!(
        "{file_name}.tmp-{}-{timestamp}",
        std::process::id()
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
}

impl WindowGeometry {
    pub fn is_likely_visible(&self) -> bool {
        const MIN_VISIBLE: f32 = -50.0;
        const MAX_COORD: f32 = 16_384.0;
        const MIN_SIZE: f32 = 100.0;

        self.x > MIN_VISIBLE
            && self.y > MIN_VISIBLE
            && self.x < MAX_COORD
            && self.y < MAX_COORD
            && self.width >= MIN_SIZE
            && self.height >= MIN_SIZE
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeSetting {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeSetting {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrayBehavior {
    #[default]
    WhenWindowOpen,
    AlwaysRunning,
    Disabled,
}

impl TrayBehavior {
    pub const ALL: [Self; 3] = [Self::WhenWindowOpen, Self::AlwaysRunning, Self::Disabled];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppUpdateBehavior {
    DoNotCheck,
    #[default]
    CheckPeriodically,
    AutomaticallyUpdate,
}

impl AppUpdateBehavior {
    pub const ALL: [Self; 3] = [
        Self::DoNotCheck,
        Self::CheckPeriodically,
        Self::AutomaticallyUpdate,
    ];
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::tempdir;

    use super::{AppSettings, BackendKind, ThemeSetting, TrayBehavior};

    #[test]
    fn files_from_older_releases_still_load() {
        let value = json!({
            "theme": "Dark",
            "cache_ttl_hours": 1,
            "tray_behavior": "AlwaysRunning",
            "preferred_backend": "volta",
            "install_timeout_secs": 600,
            "retry_delays_secs": [0, 2, 5, 15],
            "backend_shell_options": {
                "fnm": { "use_on_cd": true, "resolve_engines": true, "corepack_enabled": false },
                "asdf": { "use_on_cd": true, "resolve_engines": false, "corepack_enabled": false }
            }
        });

        let settings: AppSettings =
            serde_json::from_value(value).expect("settings JSON should deserialize");

        assert_eq!(settings.theme, ThemeSetting::Dark);
        assert_eq!(settings.tray_behavior, TrayBehavior::AlwaysRunning);
        assert!(settings.preferred_backend.is_none());
        assert_eq!(settings.backend_shell_options.len(), 1);
        assert!(settings.shell_options_for(BackendKind::Fnm).resolve_engines);
    }

    #[test]
    fn legacy_shell_options_migrate_to_fnm() {
        let temp_dir = tempdir().expect("create temp dir");
        let settings_path = temp_dir.path().join("settings.json");
        fs::write(
            &settings_path,
            r#"{ "shell_options": { "use_on_cd": false, "corepack_enabled": true } }"#,
        )
        .expect("write legacy settings");

        let loaded = AppSettings::load_from_path(&settings_path);

        let options = loaded.shell_options_for(BackendKind::Fnm);
        assert!(!options.use_on_cd);
        assert!(options.corepack_enabled);
    }

    #[test]
    fn load_from_path_quarantines_invalid_json() {
        let temp_dir = tempdir().expect("create temp dir");
        let settings_path = temp_dir.path().join("settings.json");
        fs::write(&settings_path, "{ invalid json ").expect("write invalid settings");

        let loaded = AppSettings::load_from_path(&settings_path);

        assert_eq!(loaded.theme, ThemeSetting::System);
        assert!(!settings_path.exists());

        let quarantined_files: Vec<_> = fs::read_dir(temp_dir.path())
            .expect("read temp directory")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("settings.json.corrupt-"))
            .collect();
        assert_eq!(quarantined_files.len(), 1);
    }

    #[test]
    fn save_to_path_replaces_the_file_and_leaves_no_temp_files() {
        let temp_dir = tempdir().expect("create temp dir");
        let settings_path = temp_dir.path().join("settings.json");

        for theme in [ThemeSetting::Dark, ThemeSetting::Light] {
            AppSettings {
                theme,
                ..AppSettings::default()
            }
            .save_to_path(&settings_path)
            .expect("save settings");
        }

        let loaded = AppSettings::load_from_path(&settings_path);
        assert_eq!(loaded.theme, ThemeSetting::Light);

        let has_temp_files = fs::read_dir(temp_dir.path())
            .expect("read temp directory")
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .contains("settings.json.tmp-")
            });
        assert!(!has_temp_files);
    }
}
