//! Window lifecycle: open, close, hide-to-tray, and geometry persistence.

use log::info;

use iced::Task;

use crate::message::Message;
use crate::settings::TrayBehavior;
use crate::tray;

use super::Versi;
use super::platform;

/// Wayland compositors cannot hide a window, so it is minimized there instead.
fn hide_task(id: iced::window::Id) -> Task<Message> {
    if platform::is_wayland() {
        iced::window::minimize(id, true)
    } else {
        iced::window::set_mode(id, iced::window::Mode::Hidden)
    }
}

impl Versi {
    pub(super) fn handle_window_close(&mut self) -> Task<Message> {
        self.save_window_geometry();
        if matches!(
            self.settings.tray_behavior,
            TrayBehavior::AlwaysRunning { .. }
        ) && tray::is_tray_active()
        {
            info!("Window closed: hiding to tray");
            self.hide_window()
        } else {
            info!("Window closed: exiting");
            iced::exit()
        }
    }

    /// Applies a hide that was asked for before the window existed.
    pub(super) fn handle_window_opened(&mut self, id: iced::window::Id) -> Task<Message> {
        self.window_id = Some(id);
        if self.window_visible {
            Task::none()
        } else {
            Task::batch([Task::done(Message::HideDockIcon), hide_task(id)])
        }
    }

    /// Shows the window with the installed versions reloaded: they may have changed while it
    /// was hidden.
    pub(super) fn show_window(&mut self) -> Task<Message> {
        self.window_visible = true;
        self.refresh_tray();

        let Some(id) = self.window_id else {
            return Task::none();
        };

        platform::set_dock_visible(true);
        Task::batch([
            iced::window::set_mode(id, iced::window::Mode::Windowed),
            iced::window::minimize(id, false),
            iced::window::gain_focus(id),
            self.handle_refresh_environment(),
        ])
    }

    pub(super) fn hide_window(&mut self) -> Task<Message> {
        self.window_visible = false;
        self.refresh_tray();

        let Some(id) = self.window_id else {
            return Task::none();
        };
        platform::set_dock_visible(false);
        hide_task(id)
    }

    fn save_window_geometry(&mut self) {
        if let (Some(size), Some(pos)) = (self.window_size, self.window_position) {
            self.settings.window_geometry = Some(crate::settings::WindowGeometry {
                width: size.width,
                height: size.height,
                x: pos.x,
                y: pos.y,
            });
            self.save_settings_now();
        }
    }
}
