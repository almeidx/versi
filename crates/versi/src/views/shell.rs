//! How a shell is set up for the backend, shown by Settings and by onboarding.

use iced::widget::{row, text};
use iced::{Alignment, Element, Length};

use crate::icon;
use crate::message::Message;
use crate::state::{ShellSetup, ShellStatus};
use crate::theme;

use super::widgets::{muted, push};

pub fn status(shell: &ShellSetup) -> Element<'_, Message> {
    let status = match &shell.status {
        ShellStatus::Configured => {
            return row![
                icon::check(12.0).style(theme::icon_success),
                text("Configured").style(theme::success_text),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .into();
        }
        ShellStatus::FunctionalButNotInConfig => {
            text("Working (set up outside Versi)").style(theme::success_text)
        }
        ShellStatus::NoConfigFile => muted("No config file"),
        ShellStatus::Unsupported => muted("Not available with this version manager"),
        ShellStatus::NotConfigured => text("Not configured").style(theme::warning_text),
        ShellStatus::CheckFailed => text("Could not check").style(theme::warning_text),
        ShellStatus::Configuring => muted("Configuring…"),
        // An error can wrap; filling what the button leaves keeps the button its full size.
        ShellStatus::ConfigureFailed(error) => text(format!("Failed: {error}"))
            .width(Length::Fill)
            .style(theme::danger_text),
    };
    if !shell.status.can_configure() {
        return status.into();
    }

    row![
        status,
        push("Configure", Some(Message::ConfigureShell(shell.shell_type))),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}
