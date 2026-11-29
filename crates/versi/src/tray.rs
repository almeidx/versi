use std::cell::RefCell;
use std::sync::Arc;

use iced::Subscription;
use iced::futures::SinkExt;
use thiserror::Error;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use versi_backend::{InstalledVersion, NodeVersion};

use crate::message::Message;
use crate::settings::TrayBehavior;

thread_local! {
    static TRAY_ICON: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
}

#[derive(Debug, Error)]
pub enum TrayError {
    #[cfg(target_os = "linux")]
    #[error("no tray host detected (StatusNotifierWatcher not registered on D-Bus)")]
    NoTrayHost,
    #[error("failed to decode tray icon asset: {0}")]
    IconDecode(#[from] image::ImageError),
    #[error("failed to build tray icon: {0}")]
    IconData(#[from] tray_icon::BadIcon),
    #[error("failed to initialize tray icon: {0}")]
    Init(#[from] tray_icon::Error),
}

#[derive(Debug, Clone, Copy)]
pub enum TrayMessage {
    ShowWindow,
    HideWindow,
    ToggleWindow,
    ShowContextMenu,
    OpenSettings,
    OpenAbout,
    Quit,
    SetDefault(NodeVersion),
}

pub fn init_tray(behavior: TrayBehavior) -> Result<(), TrayError> {
    if behavior == TrayBehavior::Disabled {
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    if !has_tray_host() {
        return Err(TrayError::NoTrayHost);
    }

    let rgba = image::load_from_memory(include_bytes!("../../../assets/logo.png"))?.to_rgba8();
    let (width, height) = rgba.dimensions();
    let icon = Icon::from_rgba(rgba.into_raw(), width, height)?;

    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(build_menu(&[], true)))
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(false)
        .with_tooltip("Versi")
        .with_icon(icon)
        .build()?;

    TRAY_ICON.set(Some(tray_icon));
    Ok(())
}

#[cfg(target_os = "linux")]
fn has_tray_host() -> bool {
    std::process::Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--reply-timeout=3000",
            "--dest=org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.NameHasOwner",
            "string:org.kde.StatusNotifierWatcher",
        ])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("true"))
}

pub fn destroy_tray() {
    TRAY_ICON.set(None);
}

pub fn is_tray_active() -> bool {
    TRAY_ICON.with_borrow(Option::is_some)
}

fn build_menu(installed: &[InstalledVersion], window_visible: bool) -> Menu {
    let menu = Menu::new();
    let add = |id: &str, label: &str| {
        let _ = menu.append(&MenuItem::with_id(id, label, true, None));
    };

    for entry in installed {
        let version = entry.version.to_string();
        let id = format!("set:{version}");
        if entry.is_default {
            add(&id, &format!("{version} ✓"));
        } else {
            add(&id, &version);
        }
    }
    if !installed.is_empty() {
        let _ = menu.append(&PredefinedMenuItem::separator());
    }

    if window_visible {
        add("hide_window", "Hide Versi");
    } else {
        add("show_window", "Open Versi");
    }
    add("open_settings", "Settings");
    add("open_about", "About");
    let _ = menu.append(&PredefinedMenuItem::separator());
    add("quit", "Quit");

    menu
}

fn parse_menu_event(id: &str) -> Option<TrayMessage> {
    match id {
        "show_window" => Some(TrayMessage::ShowWindow),
        "hide_window" => Some(TrayMessage::HideWindow),
        "open_settings" => Some(TrayMessage::OpenSettings),
        "open_about" => Some(TrayMessage::OpenAbout),
        "quit" => Some(TrayMessage::Quit),
        other => {
            let version = other.strip_prefix("set:").and_then(|v| v.parse().ok());
            if version.is_none() {
                log::warn!("Unknown tray menu event ID: {other}");
            }
            version.map(TrayMessage::SetDefault)
        }
    }
}

/// Rebuilds the menu and tooltip from current state. Linux shows the menu itself and reports no
/// clicks, so the menu has to be current at all times, not just when it is about to open.
pub fn refresh(installed: &[InstalledVersion], window_visible: bool) {
    TRAY_ICON.with_borrow(|tray| {
        let Some(tray) = tray else { return };
        tray.set_menu(Some(Box::new(build_menu(installed, window_visible))));

        let tooltip = match installed.iter().find(|entry| entry.is_default) {
            Some(entry) => format!("Versi - Node {}", entry.version),
            None => "Versi".to_string(),
        };
        if let Err(error) = tray.set_tooltip(Some(tooltip)) {
            log::warn!("Failed to update tray tooltip: {error}");
        }
    });
}

pub fn show_menu() {
    TRAY_ICON.with_borrow(|tray| {
        if let Some(tray) = tray {
            tray.show_menu();
        }
    });
}

pub fn tray_subscription() -> Subscription<Message> {
    Subscription::run(|| {
        iced::stream::channel(
            16,
            |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(16);

                // The handlers run on the tray's thread; a full queue drops the event.
                let menu_tx = event_tx.clone();
                MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                    if let Some(message) = parse_menu_event(event.id().as_ref()) {
                        let _ = menu_tx.try_send(message);
                    }
                })));
                TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                    let message = match event {
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } => TrayMessage::ToggleWindow,
                        TrayIconEvent::Click {
                            button: MouseButton::Right,
                            button_state: MouseButtonState::Up,
                            ..
                        } => TrayMessage::ShowContextMenu,
                        _ => return,
                    };
                    let _ = event_tx.try_send(message);
                }));

                while let Some(message) = event_rx.recv().await {
                    if output.send(Message::TrayEvent(message)).await.is_err() {
                        break;
                    }
                }

                MenuEvent::set_event_handler(None);
                TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
            },
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{TrayMessage, parse_menu_event};

    #[test]
    fn version_menu_ids_parse_back_to_the_version() {
        let version: versi_backend::NodeVersion = "v20.11.0".parse().unwrap();

        assert!(matches!(
            parse_menu_event(&format!("set:{version}")),
            Some(TrayMessage::SetDefault(parsed)) if parsed == version
        ));
        assert!(parse_menu_event("set:not-a-version").is_none());
        assert!(parse_menu_event("unknown").is_none());
    }
}
