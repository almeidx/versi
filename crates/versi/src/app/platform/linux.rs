use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{LazyLock, mpsc};
use std::time::Duration;

use iced::Task;
use iced::futures::StreamExt;
use iced::theme::Mode;

use crate::fs_utils::write_atomic;

/// GTK draws the tray icon and its menu.
pub(crate) fn init() {
    if let Err(error) = gtk::init() {
        log::warn!("Failed to initialize GTK: {error}");
    }
}

/// The application id ties the window to the desktop entry, and so to its icon and badge.
pub(crate) fn window_settings() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific {
        application_id: versi_core::APP_ID.to_string(),
        ..Default::default()
    }
}

/// The desktop's colour scheme, now and whenever it changes. Iced's own detection forgets it
/// each time a window opens, as Linux windows do not report one.
pub(crate) fn system_theme() -> Task<Mode> {
    let preferences = mundy::Preferences::stream(mundy::Interest::ColorScheme);
    Task::stream(
        preferences.map(|preferences| match preferences.color_scheme {
            mundy::ColorScheme::NoPreference => Mode::None,
            mundy::ColorScheme::Light => Mode::Light,
            mundy::ColorScheme::Dark => Mode::Dark,
        }),
    )
}

/// Whether something on the session bus shows tray icons. Without it close-to-tray and
/// start-minimized would hide the window with no way to bring it back.
pub(crate) async fn has_tray_host() -> bool {
    const TIMEOUT: Duration = Duration::from_secs(3);

    let probe = async {
        let reply = zbus::Connection::session()
            .await?
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &"org.kde.StatusNotifierWatcher",
            )
            .await?;
        reply.body().deserialize::<bool>()
    };
    match tokio::time::timeout(TIMEOUT, probe).await {
        Ok(Ok(has_owner)) => has_owner,
        Ok(Err(error)) => {
            log::warn!("Failed to look for a tray host: {error}");
            false
        }
        Err(_) => {
            log::warn!("Timed out looking for a tray host");
            false
        }
    }
}

/// How often to call `pump_tray_events` while the tray icon exists.
pub(crate) const TRAY_TICK: Duration = Duration::from_millis(100);

/// The tray icon and its menu live on GTK, which has no main loop of its own under iced.
pub(crate) fn pump_tray_events() {
    while gtk::events_pending() {
        gtk::main_iteration();
    }
}

pub(crate) fn set_update_badge(visible: bool) {
    static SENDER: LazyLock<mpsc::Sender<bool>> = LazyLock::new(|| {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || run_badge_worker(&receiver));
        sender
    });
    let _ = SENDER.send(visible);
}

/// Launchers drop the badge once its sender leaves the bus, so the connection stays open.
fn run_badge_worker(receiver: &mpsc::Receiver<bool>) {
    let mut connection = None;

    while let Ok(visible) = receiver.recv() {
        let result = zbus::block_on(async {
            let connection = match &mut connection {
                Some(connection) => connection,
                closed => closed.insert(zbus::Connection::session().await?),
            };
            emit_badge_update(connection, visible).await
        });
        if let Err(error) = result {
            log::debug!("Failed to set update badge: {error}");
            connection = None;
        }
    }
}

async fn emit_badge_update(connection: &zbus::Connection, visible: bool) -> zbus::Result<()> {
    let props = HashMap::from([
        ("count", zbus::Variant::from(i64::from(visible))),
        ("count-visible", zbus::Variant::from(visible)),
    ]);

    connection
        .emit_signal(
            None::<zbus::names::BusName>,
            "/",
            "com.canonical.Unity.LauncherEntry",
            "Update",
            &(
                format!("application://{}", versi_core::DESKTOP_ENTRY_FILENAME),
                props,
            ),
        )
        .await
}

/// Whether the window system can hide a window, which Wayland cannot. This is how winit chooses
/// between Wayland and X11. Ask before the event loop is created, as connecting to Wayland
/// removes `WAYLAND_SOCKET`.
pub(crate) fn can_hide_window() -> bool {
    !["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .iter()
        .any(|name| std::env::var(name).is_ok_and(|value| !value.is_empty()))
}

pub(crate) fn set_dock_visible(_visible: bool) {}

/// Whether the session starts Versi from `entry`. Desktops turn an entry off by editing it.
pub(crate) fn launches_at_login(entry: &Path) -> bool {
    std::fs::read_to_string(entry).is_ok_and(|content| {
        !content
            .lines()
            .filter_map(|line| line.split_once('='))
            .any(|(key, value)| {
                matches!(
                    (key.trim(), value.trim()),
                    ("Hidden", "true") | ("X-GNOME-Autostart-enabled", "false")
                )
            })
    })
}

/// Whether Versi made `entry`. The desktop's autostart settings put a copy of the packaged
/// desktop file at the same path, and only that file names a window class.
pub(crate) fn is_own_login_entry(entry: &Path) -> bool {
    !std::fs::read_to_string(entry).is_ok_and(|content| {
        content
            .lines()
            .any(|line| line.starts_with("StartupWMClass="))
    })
}

/// Creates or removes `entry`. After a failure it is as it was.
pub(crate) fn set_launch_at_login(entry: &Path, enable: bool) -> io::Result<()> {
    if !enable {
        return match std::fs::remove_file(entry) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }

    let exec_entry = desktop_exec_for_path(&std::env::current_exe()?);
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Versi\n\
         Exec={exec_entry}\n\
         X-GNOME-Autostart-enabled=true\n"
    );

    write_atomic(entry, content.as_bytes())
}

fn desktop_exec_for_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if raw.chars().any(char::is_whitespace) {
        let escaped = raw.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        raw.into_owned()
    }
}

pub(crate) fn reveal_in_file_manager(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{desktop_exec_for_path, launches_at_login, set_launch_at_login};

    #[test]
    fn an_entry_the_desktop_turned_off_does_not_launch_until_it_is_turned_on_again() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let entry = dir.path().join("versi.desktop");

        for turned_off in ["Hidden=true", "X-GNOME-Autostart-enabled = false"] {
            std::fs::write(
                &entry,
                format!("[Desktop Entry]\nExec=versi\n{turned_off}\n"),
            )
            .expect("write entry");
            assert!(!launches_at_login(&entry), "{turned_off}");

            set_launch_at_login(&entry, true).expect("turn on");
            assert!(launches_at_login(&entry));
        }
    }

    #[test]
    fn desktop_exec_quotes_only_paths_with_whitespace() {
        assert_eq!(
            desktop_exec_for_path(Path::new("/opt/Versi App/versi")),
            "\"/opt/Versi App/versi\""
        );
        assert_eq!(
            desktop_exec_for_path(Path::new("/usr/local/bin/versi")),
            "/usr/local/bin/versi"
        );
    }
}
