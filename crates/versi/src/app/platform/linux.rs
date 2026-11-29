use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{LazyLock, mpsc};
use std::time::Duration;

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

pub(crate) fn set_dock_visible(_visible: bool) {}

pub(crate) fn is_wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE").map_or_else(
        |_| std::env::var_os("WAYLAND_DISPLAY").is_some(),
        |session| session == "wayland",
    )
}

pub(crate) fn set_launch_at_login(enable: bool) -> io::Result<()> {
    let autostart_dir = dirs::config_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no config directory"))?
        .join("autostart");
    let desktop_path = autostart_dir.join(versi_core::DESKTOP_ENTRY_FILENAME);

    if !enable {
        return match std::fs::remove_file(&desktop_path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }

    let exec_entry = desktop_exec_for_path(&std::env::current_exe()?);
    let entry = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Versi\n\
         Exec={exec_entry}\n\
         X-GNOME-Autostart-enabled=true\n"
    );

    std::fs::create_dir_all(&autostart_dir)?;
    std::fs::write(&desktop_path, entry)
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

    use super::desktop_exec_for_path;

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
