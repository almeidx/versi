use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use versi_backend::ShellFlag;

use crate::backend_kind::BackendKind;
use crate::fs_utils::{quarantine_invalid_file, write_atomic};

/// Shell-init flags the user turned on or off, by [`ShellFlag::key`].
type ShellFlags = BTreeMap<String, bool>;

/// User preferences. Every field has a default, and unknown fields are ignored, so files
/// written by older or newer releases keep loading.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeSetting,
    pub tray_behavior: TrayBehavior,
    pub start_minimized: bool,
    pub launch_at_login: bool,

    #[serde(deserialize_with = "deserialize_backend_shell_options")]
    backend_shell_options: HashMap<BackendKind, ShellFlags>,

    /// Pre-multi-backend location of the fnm shell options; migrated on load.
    #[serde(skip_serializing)]
    shell_options: Option<ShellFlags>,

    #[serde(deserialize_with = "deserialize_preferred_backend")]
    pub preferred_backend: Option<BackendKind>,

    pub debug_logging: bool,
    pub app_update_behavior: AppUpdateBehavior,
    pub window_geometry: Option<WindowGeometry>,
}

/// Settings written by older releases may name a backend that no longer
/// exists; its options are dropped instead of rejecting the whole file.
fn deserialize_backend_shell_options<'de, D>(
    deserializer: D,
) -> Result<HashMap<BackendKind, ShellFlags>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = HashMap::<String, ShellFlags>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .filter_map(|(name, flags)| BackendKind::from_name(&name).map(|kind| (kind, flags)))
        .collect())
}

/// Like the shell options, a backend that no longer exists reads as unset.
fn deserialize_preferred_backend<'de, D>(deserializer: D) -> Result<Option<BackendKind>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(raw.as_deref().and_then(BackendKind::from_name))
}

impl AppSettings {
    /// Loads the settings; a missing or unreadable file gives the defaults, and one that does
    /// not parse is moved aside first.
    pub fn load(path: &Path) -> Self {
        let mut settings = match std::fs::read_to_string(path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_else(|error| {
                warn_settings_io(&format!(
                    "Failed to parse settings file at {}: {error}",
                    path.display()
                ));
                quarantine_invalid_file(path);
                Self::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                warn_settings_io(&format!(
                    "Failed to read settings file at {}: {error}",
                    path.display()
                ));
                Self::default()
            }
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

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, &serde_json::to_vec_pretty(self)?)
    }

    /// Whether `flag` of `backend`'s shell init line is on: the user's choice, or its default.
    pub fn shell_flag(&self, backend: BackendKind, flag: &ShellFlag) -> bool {
        self.backend_shell_options
            .get(&backend)
            .and_then(|flags| flags.get(flag.key))
            .copied()
            .unwrap_or(flag.default)
    }

    pub fn set_shell_flag(&mut self, backend: BackendKind, key: &str, enabled: bool) {
        self.backend_shell_options
            .entry(backend)
            .or_default()
            .insert(key.to_string(), enabled);
    }
}

/// Settings load before logging is set up, so problems also go to stderr.
fn warn_settings_io(message: &str) {
    eprintln!("Versi settings warning: {message}");
    log::warn!("{message}");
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
    use versi_backend::ShellFlag;

    use super::{AppSettings, BackendKind, ThemeSetting, TrayBehavior};

    fn flag(key: &'static str, default: bool) -> ShellFlag {
        ShellFlag {
            key,
            flag: "",
            label: "",
            default,
        }
    }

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
                "fnm": { "use_on_cd": false, "resolve_engines": true, "corepack_enabled": false },
                "asdf": { "use_on_cd": true, "resolve_engines": false, "corepack_enabled": false }
            }
        });

        let settings: AppSettings =
            serde_json::from_value(value).expect("settings JSON should deserialize");

        assert_eq!(settings.theme, ThemeSetting::Dark);
        assert_eq!(settings.tray_behavior, TrayBehavior::AlwaysRunning);
        assert!(settings.preferred_backend.is_none());
        assert_eq!(settings.backend_shell_options.len(), 1);
        assert!(settings.shell_flag(BackendKind::Fnm, &flag("resolve_engines", false)));
        assert!(!settings.shell_flag(BackendKind::Fnm, &flag("use_on_cd", true)));
    }

    #[test]
    fn legacy_shell_options_migrate_to_fnm_and_missing_flags_keep_their_default() {
        let temp_dir = tempdir().expect("create temp dir");
        let settings_path = temp_dir.path().join("settings.json");
        fs::write(
            &settings_path,
            r#"{ "shell_options": { "use_on_cd": false, "corepack_enabled": true } }"#,
        )
        .expect("write legacy settings");

        let loaded = AppSettings::load(&settings_path);

        assert!(!loaded.shell_flag(BackendKind::Fnm, &flag("use_on_cd", true)));
        assert!(loaded.shell_flag(BackendKind::Fnm, &flag("corepack_enabled", false)));
        assert!(loaded.shell_flag(BackendKind::Fnm, &flag("resolve_engines", true)));
        assert!(loaded.shell_flag(BackendKind::Nvm, &flag("use_on_cd", true)));
    }

    #[test]
    fn load_quarantines_invalid_json() {
        let temp_dir = tempdir().expect("create temp dir");
        let settings_path = temp_dir.path().join("settings.json");
        fs::write(&settings_path, "{ invalid json ").expect("write invalid settings");

        let loaded = AppSettings::load(&settings_path);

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
    fn save_replaces_the_file_keeps_what_load_reads_and_leaves_no_temp_files() {
        let temp_dir = tempdir().expect("create temp dir");
        let settings_path = temp_dir.path().join("settings.json");

        for theme in [ThemeSetting::Dark, ThemeSetting::Light] {
            let mut settings = AppSettings {
                theme,
                preferred_backend: Some(BackendKind::Pnpm),
                ..AppSettings::default()
            };
            settings.set_shell_flag(BackendKind::Fnm, "use_on_cd", false);
            settings.save(&settings_path).expect("save settings");
        }

        let loaded = AppSettings::load(&settings_path);
        assert_eq!(loaded.theme, ThemeSetting::Light);
        assert_eq!(loaded.preferred_backend, Some(BackendKind::Pnpm));
        assert!(!loaded.shell_flag(BackendKind::Fnm, &flag("use_on_cd", true)));

        let file_names: Vec<_> = fs::read_dir(temp_dir.path())
            .expect("read temp directory")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(file_names, ["settings.json"]);
    }
}
