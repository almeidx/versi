use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use versi_backend::ShellFlag;

use crate::app::platform;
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
    /// not parse is moved aside first. Launch at login follows the system's `login_entry`.
    pub fn load(path: &Path, login_entry: &Path) -> Self {
        let launch_at_login = platform::launches_at_login(login_entry);
        // With no saved tray choice, an entry Versi made shows what it was. The desktop's own
        // autostart settings make one whatever the tray does.
        let unsaved = || Self {
            tray_behavior: if launch_at_login && platform::is_own_login_entry(login_entry) {
                TrayBehavior::AlwaysRunning { launch_at_login }
            } else {
                TrayBehavior::default()
            },
            ..Self::default()
        };
        let mut settings = match std::fs::read_to_string(path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_else(|error| {
                warn_settings_io(&format!(
                    "Failed to parse settings file at {}: {error}",
                    path.display()
                ));
                quarantine_invalid_file(path);
                unsaved()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => unsaved(),
            Err(error) => {
                warn_settings_io(&format!(
                    "Failed to read settings file at {}: {error}",
                    path.display()
                ));
                unsaved()
            }
        };
        if let TrayBehavior::AlwaysRunning { .. } = settings.tray_behavior {
            settings.tray_behavior = TrayBehavior::AlwaysRunning { launch_at_login };
        }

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
        write_atomic(path, &self.to_json()?)
    }

    fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        /// Older releases read launch at login from a field of its own.
        #[derive(Serialize)]
        struct SettingsFile<'a> {
            #[serde(flatten)]
            settings: &'a AppSettings,
            launch_at_login: bool,
        }
        serde_json::to_vec_pretty(&SettingsFile {
            settings: self,
            launch_at_login: self.tray_behavior.launches_at_login(),
        })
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

/// When the tray icon shows. Versi offers launch at login only while the icon keeps it running;
/// otherwise a login entry is the desktop's business.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "TrayBehaviorName", into = "TrayBehaviorName")]
pub enum TrayBehavior {
    #[default]
    WhenWindowOpen,
    AlwaysRunning {
        launch_at_login: bool,
    },
    Disabled,
}

impl TrayBehavior {
    pub fn launches_at_login(self) -> bool {
        matches!(
            self,
            Self::AlwaysRunning {
                launch_at_login: true
            }
        )
    }

    /// What can be chosen from here; staying on keeps launch at login as it is.
    pub fn choices(self) -> &'static [Self; 3] {
        const fn choices(launch_at_login: bool) -> [TrayBehavior; 3] {
            [
                TrayBehavior::WhenWindowOpen,
                TrayBehavior::AlwaysRunning { launch_at_login },
                TrayBehavior::Disabled,
            ]
        }
        if self.launches_at_login() {
            const { &choices(true) }
        } else {
            const { &choices(false) }
        }
    }
}

/// How the settings file spells a [`TrayBehavior`]; the login entry has the rest.
#[derive(Serialize, Deserialize)]
enum TrayBehaviorName {
    WhenWindowOpen,
    AlwaysRunning,
    Disabled,
}

impl From<TrayBehaviorName> for TrayBehavior {
    fn from(name: TrayBehaviorName) -> Self {
        match name {
            TrayBehaviorName::WhenWindowOpen => Self::WhenWindowOpen,
            TrayBehaviorName::AlwaysRunning => Self::AlwaysRunning {
                launch_at_login: false,
            },
            TrayBehaviorName::Disabled => Self::Disabled,
        }
    }
}

impl From<TrayBehavior> for TrayBehaviorName {
    fn from(behavior: TrayBehavior) -> Self {
        match behavior {
            TrayBehavior::WhenWindowOpen => Self::WhenWindowOpen,
            TrayBehavior::AlwaysRunning { .. } => Self::AlwaysRunning,
            TrayBehavior::Disabled => Self::Disabled,
        }
    }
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
        assert_eq!(
            settings.tray_behavior,
            TrayBehavior::AlwaysRunning {
                launch_at_login: false
            }
        );
        assert!(settings.preferred_backend.is_none());
        assert_eq!(settings.backend_shell_options.len(), 1);
        assert!(settings.shell_flag(BackendKind::Fnm, &flag("resolve_engines", false)));
        assert!(!settings.shell_flag(BackendKind::Fnm, &flag("use_on_cd", true)));
    }

    #[test]
    fn unknown_fields_are_skipped_whatever_they_hold() {
        let temp_dir = tempdir().expect("create temp dir");
        let settings_path = temp_dir.path().join("settings.json");

        for unknown in ["1e400", r#""\ud800""#] {
            let content =
                format!(r#"{{ "theme": "Dark", "tray_behavior": "Disabled", "new": {unknown} }}"#);
            fs::write(&settings_path, content).expect("write settings");

            let loaded = AppSettings::load(&settings_path, &temp_dir.path().join("login-entry"));

            assert_eq!(loaded.theme, ThemeSetting::Dark, "{unknown}");
            assert_eq!(loaded.tray_behavior, TrayBehavior::Disabled, "{unknown}");
        }
    }

    #[test]
    fn the_tray_drop_down_offers_the_current_setting_unchanged() {
        for behavior in [
            TrayBehavior::WhenWindowOpen,
            TrayBehavior::AlwaysRunning {
                launch_at_login: false,
            },
            TrayBehavior::AlwaysRunning {
                launch_at_login: true,
            },
            TrayBehavior::Disabled,
        ] {
            assert!(behavior.choices().contains(&behavior), "{behavior:?}");
        }
    }

    #[test]
    fn the_tray_setting_is_written_as_the_two_fields_every_release_reads() {
        for (behavior, name, launch_at_login) in [
            (TrayBehavior::WhenWindowOpen, "WhenWindowOpen", false),
            (
                TrayBehavior::AlwaysRunning {
                    launch_at_login: false,
                },
                "AlwaysRunning",
                false,
            ),
            (
                TrayBehavior::AlwaysRunning {
                    launch_at_login: true,
                },
                "AlwaysRunning",
                true,
            ),
            (TrayBehavior::Disabled, "Disabled", false),
        ] {
            let settings = AppSettings {
                tray_behavior: behavior,
                ..AppSettings::default()
            };

            let json = settings.to_json().expect("serialize settings");
            let value: serde_json::Value = serde_json::from_slice(&json).expect("read them back");
            assert_eq!(value["tray_behavior"], name);
            assert_eq!(value["launch_at_login"], launch_at_login);
        }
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

        let loaded = AppSettings::load(&settings_path, &temp_dir.path().join("login-entry"));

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

        let loaded = AppSettings::load(&settings_path, &temp_dir.path().join("login-entry"));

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

        let loaded = AppSettings::load(&settings_path, &temp_dir.path().join("login-entry"));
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
