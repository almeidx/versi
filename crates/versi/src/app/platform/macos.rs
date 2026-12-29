use std::io;
use std::path::Path;
use std::time::Duration;

use iced::Task;
use iced::theme::Mode;

use crate::fs_utils::write_atomic;

pub(crate) fn init() {}

pub(crate) fn window_settings() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific::default()
}

/// The system's appearance; iced reports its changes.
pub(crate) fn system_theme() -> Task<Mode> {
    iced::system::theme()
}

/// The menu bar always takes status items.
#[allow(clippy::unused_async)]
pub(crate) async fn has_tray_host() -> bool {
    true
}

pub(crate) const TRAY_TICK: Duration = Duration::from_secs(1);

pub(crate) fn pump_tray_events() {}

pub(crate) fn set_update_badge(visible: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let tile = app.dockTile();
    if visible {
        tile.setBadgeLabel(Some(&NSString::from_str("1")));
    } else {
        tile.setBadgeLabel(None);
    }
}

pub(crate) fn can_hide_window() -> bool {
    true
}

pub(crate) fn set_dock_visible(visible: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let policy = if visible {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    };
    app.setActivationPolicy(policy);
}

/// Whether launchd starts Versi from `entry`.
pub(crate) fn launches_at_login(entry: &Path) -> bool {
    entry.is_file()
}

/// Nothing but Versi makes a launch agent with its name.
pub(crate) fn is_own_login_entry(_entry: &Path) -> bool {
    true
}

/// Creates or removes `entry`. After a failure it is as it was.
pub(crate) fn set_launch_at_login(entry: &Path, enable: bool) -> io::Result<()> {
    if !enable {
        return match std::fs::remove_file(entry) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }

    let exe = std::env::current_exe()?;
    let bundle_root = exe
        .ancestors()
        .find(|ancestor| ancestor.extension().is_some_and(|ext| ext == "app"));

    let arguments = match bundle_root {
        Some(bundle) => format!(
            "<string>open</string>\n    <string>-a</string>\n    <string>{}</string>",
            escape_xml(&bundle.to_string_lossy())
        ),
        None => format!("<string>{}</string>", escape_xml(&exe.to_string_lossy())),
    };

    let app_id = versi_core::APP_ID;
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{app_id}</string>
    <key>ProgramArguments</key>
    <array>
    {arguments}
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
</dict>
</plist>
"#
    );

    write_atomic(entry, plist.as_bytes())
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(crate) fn reveal_in_file_manager(path: &Path) {
    let _ = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
}
