//! How a shell is set up for the backend, shown by Settings and by onboarding.

use iced::widget::{row, text};
use iced::{Alignment, Element};

use crate::icon;
use crate::message::Message;
use crate::state::{ShellSetup, ShellStatus};
use crate::theme;

use super::widgets::{muted, push};

pub fn status(shell: &ShellSetup) -> Element<'_, Message> {
    if shell.configuring {
        return muted("Configuring…").into();
    }

    let problem = match &shell.status {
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
            return text("Working (set up outside Versi)")
                .style(theme::success_text)
                .into();
        }
        ShellStatus::NoConfigFile => muted("No config file"),
        ShellStatus::Unsupported => {
            return muted("Not available with this version manager").into();
        }
        ShellStatus::NotConfigured => text("Not configured").style(theme::warning_text),
        ShellStatus::CheckFailed => text("Could not check").style(theme::warning_text),
        ShellStatus::ConfigureFailed(error) => {
            text(format!("Failed: {error}")).style(theme::danger_text)
        }
    };

    row![
        problem,
        push("Configure", Some(Message::ConfigureShell(shell.shell_type))),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}
