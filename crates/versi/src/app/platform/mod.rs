#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
pub(crate) use linux::*;
#[cfg(target_os = "macos")]
pub(crate) use macos::*;

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tempfile::{TempDir, tempdir};
    use versi_core::AppPaths;

    use super::super::{Versi, test_app};
    use super::launches_at_login;
    use crate::message::Message;
    use crate::settings::{AppSettings, TrayBehavior};

    const LAUNCHING: TrayBehavior = TrayBehavior::AlwaysRunning {
        launch_at_login: true,
    };
    const NOT_LAUNCHING: TrayBehavior = TrayBehavior::AlwaysRunning {
        launch_at_login: false,
    };

    fn paths_in(dir: &Path) -> AppPaths {
        AppPaths {
            config_dir: dir.join("config"),
            cache_dir: dir.join("cache"),
            data_dir: dir.join("data"),
            login_entry: dir.join("login/entry"),
        }
    }

    /// An app past its loading screen, so that it can report errors, with its files in `dir`.
    fn app_in(dir: &TempDir, behavior: TrayBehavior) -> Versi {
        let mut app = test_app();
        app.paths = paths_in(dir.path());
        app.settings.tray_behavior = behavior;
        app
    }

    const MISSING: Option<&str> = None;
    const CORRUPT: Option<&str> = Some("{ invalid");
    const ALWAYS: Option<&str> =
        Some(r#"{"tray_behavior":"AlwaysRunning","launch_at_login":false}"#);
    const ALWAYS_LAUNCHING: Option<&str> =
        Some(r#"{"tray_behavior":"AlwaysRunning","launch_at_login":true}"#);
    const NEVER: Option<&str> = Some(r#"{"tray_behavior":"Disabled","launch_at_login":false}"#);
    /// What older releases saved when they could not remove the entry.
    const NEVER_LAUNCHING: Option<&str> =
        Some(r#"{"tray_behavior":"Disabled","launch_at_login":true}"#);

    /// The tray setting after a start with `file` as the settings.
    fn start_with(file: Option<&str>, create_entry: impl Fn(&Path)) -> TrayBehavior {
        let dir = tempdir().expect("create temp dir");
        let paths = paths_in(dir.path());
        paths.ensure_dirs().expect("create directories");
        if let Some(content) = file {
            std::fs::write(paths.settings_file(), content).expect("write settings");
        }
        create_entry(&paths.login_entry);

        let settings = AppSettings::load(&paths.settings_file(), &paths.login_entry);
        Versi::new(settings, paths, false).0.settings.tray_behavior
    }

    fn create_own_entry(entry: &Path) {
        super::set_launch_at_login(entry, true).expect("create entry");
    }

    /// The desktop's autostart settings copy the packaged desktop file.
    #[cfg(target_os = "linux")]
    fn create_desktop_entry(entry: &Path) {
        std::fs::create_dir_all(entry.parent().expect("entry has a directory"))
            .expect("create directory");
        std::fs::write(
            entry,
            include_str!("../../../../../data/dev.almeidx.versi.desktop"),
        )
        .expect("write entry");
    }

    #[test]
    fn start_up_keeps_a_saved_tray_choice_and_takes_launch_at_login_from_the_entry() {
        for (file, without_entry, with_entry) in [
            (MISSING, TrayBehavior::WhenWindowOpen, LAUNCHING),
            (CORRUPT, TrayBehavior::WhenWindowOpen, LAUNCHING),
            (ALWAYS, NOT_LAUNCHING, LAUNCHING),
            (ALWAYS_LAUNCHING, NOT_LAUNCHING, LAUNCHING),
            (NEVER, TrayBehavior::Disabled, TrayBehavior::Disabled),
            (
                NEVER_LAUNCHING,
                TrayBehavior::Disabled,
                TrayBehavior::Disabled,
            ),
        ] {
            assert_eq!(start_with(file, |_| {}), without_entry, "{file:?}");
            assert_eq!(start_with(file, create_own_entry), with_entry, "{file:?}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn start_up_with_the_desktops_entry_never_changes_the_tray() {
        for (file, expected) in [
            (MISSING, TrayBehavior::WhenWindowOpen),
            (CORRUPT, TrayBehavior::WhenWindowOpen),
            (ALWAYS, LAUNCHING),
            (NEVER, TrayBehavior::Disabled),
        ] {
            assert_eq!(start_with(file, create_desktop_entry), expected, "{file:?}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_unticking_the_box_removes_the_desktops_entry() {
        let dir = tempdir().expect("create temp dir");
        let mut app = app_in(&dir, TrayBehavior::Disabled);
        create_desktop_entry(&app.paths.login_entry);

        for next in [TrayBehavior::WhenWindowOpen, TrayBehavior::Disabled] {
            let _ = app.update(Message::TrayBehaviorChanged(NOT_LAUNCHING));
            assert_eq!(app.settings.tray_behavior, LAUNCHING);

            let _ = app.update(Message::TrayBehaviorChanged(next));
            assert_eq!(app.settings.tray_behavior, next);
            assert!(launches_at_login(&app.paths.login_entry));
        }

        let _ = app.update(Message::TrayBehaviorChanged(NOT_LAUNCHING));
        let _ = app.update(Message::TrayBehaviorChanged(NOT_LAUNCHING));
        assert_eq!(app.settings.tray_behavior, NOT_LAUNCHING);
        assert!(!app.paths.login_entry.exists());
    }

    #[test]
    fn leaving_the_tray_or_unticking_the_box_removes_the_entry() {
        for next in [
            NOT_LAUNCHING,
            TrayBehavior::WhenWindowOpen,
            TrayBehavior::Disabled,
        ] {
            let dir = tempdir().expect("create temp dir");
            let mut app = app_in(&dir, NOT_LAUNCHING);

            let _ = app.update(Message::TrayBehaviorChanged(LAUNCHING));
            assert!(launches_at_login(&app.paths.login_entry));

            let _ = app.update(Message::TrayBehaviorChanged(next));
            assert_eq!(app.settings.tray_behavior, next);
            assert!(!app.paths.login_entry.exists());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn leaving_the_tray_removes_versis_entry_after_the_desktop_rewrote_it() {
        for rewritten in [
            "[Desktop Entry]\nType=Application\nName=Versi\nExec=versi\n\
             X-GNOME-Autostart-enabled=true\nHidden=false\n",
            "[Desktop Entry]\nExec=versi\nName=Versi\nType=Application\n\
             X-GNOME-Autostart-enabled=true\n",
        ] {
            let dir = tempdir().expect("create temp dir");
            let mut app = app_in(&dir, NOT_LAUNCHING);
            let _ = app.update(Message::TrayBehaviorChanged(LAUNCHING));
            std::fs::write(&app.paths.login_entry, rewritten).expect("rewrite entry");

            let _ = app.update(Message::TrayBehaviorChanged(TrayBehavior::Disabled));

            assert!(!app.paths.login_entry.exists(), "{rewritten}");
        }
    }

    #[test]
    fn an_entry_that_cannot_be_removed_keeps_the_tray_and_the_ticked_box() {
        for next in [
            NOT_LAUNCHING,
            TrayBehavior::WhenWindowOpen,
            TrayBehavior::Disabled,
        ] {
            let dir = tempdir().expect("create temp dir");
            let mut app = app_in(&dir, LAUNCHING);
            // Removing a file fails on a directory, even for root.
            std::fs::create_dir_all(&app.paths.login_entry).expect("create directory");

            let _ = app.update(Message::TrayBehaviorChanged(next));

            assert_eq!(app.settings.tray_behavior, LAUNCHING);
            assert_eq!(app.main_state().notices.len(), 1);
        }
    }

    #[test]
    fn an_entry_that_cannot_be_created_leaves_the_box_unticked() {
        let dir = tempdir().expect("create temp dir");
        let mut app = app_in(&dir, NOT_LAUNCHING);
        std::fs::write(dir.path().join("login"), "").expect("block the entry's directory");

        let _ = app.update(Message::TrayBehaviorChanged(LAUNCHING));

        assert_eq!(app.settings.tray_behavior, NOT_LAUNCHING);
        assert_eq!(app.main_state().notices.len(), 1);
    }
}
