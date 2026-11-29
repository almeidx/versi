//! Window lifecycle: open, close, hide-to-tray, and geometry persistence.
//!
//! Handles messages: `WindowClose`, `WindowOpened`

use log::info;

use iced::Task;

use crate::message::Message;
use crate::settings::TrayBehavior;
use crate::state::AppState;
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
        if self.settings.tray_behavior == TrayBehavior::AlwaysRunning && tray::is_tray_active() {
            info!("Window closed: hiding to tray");
            self.hide_window()
        } else {
            info!("Window closed: exiting");
            iced::exit()
        }
    }

    pub(super) fn handle_window_opened(&mut self, id: iced::window::Id) -> Task<Message> {
        self.window_id = Some(id);
        if self.pending_show {
            self.pending_show = false;
            self.show_window()
        } else if self.pending_minimize {
            self.pending_minimize = false;
            self.window_visible = false;
            self.refresh_tray();
            Task::batch([Task::done(Message::HideDockIcon), hide_task(id)])
        } else {
            Task::none()
        }
    }

    /// Shows and focuses the window, or defers that until it has opened.
    pub(super) fn show_window(&mut self) -> Task<Message> {
        self.pending_minimize = false;
        self.window_visible = true;
        self.refresh_tray();

        let Some(id) = self.window_id else {
            self.pending_show = true;
            return Task::none();
        };

        let needs_refresh = matches!(&self.state, AppState::Main(state)
            if state.env.installed_versions.is_empty() && !state.env.loading);

        platform::set_dock_visible(true);
        let mut tasks = vec![
            iced::window::set_mode(id, iced::window::Mode::Windowed),
            iced::window::minimize(id, false),
            iced::window::gain_focus(id),
        ];
        if needs_refresh {
            tasks.push(Task::done(Message::RefreshEnvironment));
        }
        Task::batch(tasks)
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

    pub(super) fn save_window_geometry(&mut self) {
        if let (Some(size), Some(pos)) = (self.window_size, self.window_position) {
            self.settings.window_geometry = Some(crate::settings::WindowGeometry {
                width: size.width,
                height: size.height,
                x: pos.x,
                y: pos.y,
            });
            self.save_settings_with_log_sync();
        }
    }
}
