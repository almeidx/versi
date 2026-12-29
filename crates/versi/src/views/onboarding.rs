//! First-run setup: pick a version manager, install it, hook it into the shell.

use iced::widget::{button, center, column, container, row, text};
use iced::{Alignment, Element, Length};

use crate::backend_kind::BackendKind;
use crate::icon;
use crate::message::Message;
use crate::state::{BackendInstall, OnboardingState, OnboardingStep};
use crate::theme;

use super::widgets::{dialog_button, fill, heading, horizontal_line, muted};

/// `preferred` is the version manager the user picked, if any; the default one is set up
/// otherwise.
pub fn view(state: &OnboardingState, preferred: Option<BackendKind>) -> Element<'_, Message> {
    let backend = preferred.unwrap_or(BackendKind::DEFAULT);
    let step = state.step();
    let position = step.position() + 1;

    let (title, body): (String, Element<Message>) = match step {
        OnboardingStep::Welcome => (
            "Welcome to Versi".to_string(),
            column![
                text("Versi manages your Node.js versions through a version manager installed on your system."),
                text(format!("The next steps set up {backend}.")),
            ]
            .spacing(8)
            .into(),
        ),
        OnboardingStep::SelectBackend => ("Choose a version manager".to_string(), select_backend(preferred)),
        OnboardingStep::InstallBackend => (format!("Install {backend}"), install_backend(state, backend)),
        OnboardingStep::ConfigureShell => ("Set up your shell".to_string(), configure_shell(state, backend)),
    };

    let next_label = if step == OnboardingStep::ConfigureShell {
        "Finish"
    } else {
        "Continue"
    };

    let footer = row![
        muted(format!("Step {position} of {}", OnboardingStep::ALL.len())),
        fill(),
        dialog_button(
            "Back",
            state.previous_step().map(|_| Message::OnboardingBack),
            theme::push
        ),
        dialog_button(
            next_label,
            state
                .can_continue(preferred)
                .then_some(Message::OnboardingNext),
            theme::primary,
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    center(
        container(
            column![
                heading(title).size(20),
                container(body).height(Length::Fill),
                horizontal_line(),
                footer,
            ]
            .spacing(16),
        )
        .padding(24)
        .max_width(560)
        .max_height(420),
    )
    .into()
}

fn select_backend<'a>(preferred: Option<BackendKind>) -> Element<'a, Message> {
    let mut options = column![text("Versi can work with any of these:")].spacing(8);
    for kind in BackendKind::ALL {
        let selected = preferred == Some(kind);
        let mut label = row![text(kind.provider().display_name())]
            .spacing(8)
            .align_y(Alignment::Center);
        if selected {
            label = label
                .push(fill())
                .push(icon::check(13.0).style(theme::icon_accent));
        }
        options = options.push(
            button(label)
                .on_press(Message::OnboardingSelectBackend(kind))
                .padding([8, 12])
                .width(Length::Fill)
                .style(theme::option(selected)),
        );
    }
    options.into()
}

fn install_backend(state: &OnboardingState, backend: BackendKind) -> Element<'_, Message> {
    let mut content = column![text(format!(
        "{backend} was not found on your system. Versi can download and run its official installer."
    ))]
    .spacing(10);

    match state.install() {
        BackendInstall::Running => {
            content = content.push(muted(format!("Installing {backend}…")));
        }
        BackendInstall::Confirming { .. } => {
            content = content
                .push(
                    text("The installer is downloaded without checksum verification. Continue only if you trust the source.")
                        .style(theme::danger_text),
                )
                .push(
                    row![
                        dialog_button(
                            "Cancel",
                            Some(Message::OnboardingCancelInstallBackend),
                            theme::push,
                        ),
                        dialog_button(
                            "Install Anyway",
                            Some(Message::OnboardingConfirmInstallBackend),
                            theme::destructive,
                        ),
                    ]
                    .spacing(8),
                );
        }
        install @ (BackendInstall::Idle | BackendInstall::Failed(_)) => {
            let mut label = format!("Install {backend}");
            if let BackendInstall::Failed(error) = install {
                content = content
                    .push(text(format!("Installation failed: {error}")).style(theme::danger_text));
                label = "Retry".to_string();
            }
            content = content
                .push(dialog_button(
                    label,
                    Some(Message::OnboardingInstallBackend),
                    theme::primary,
                ))
                .push(muted("Installer downloads are not checksum-verified."));
        }
    }

    content.into()
}

fn configure_shell(state: &OnboardingState, backend: BackendKind) -> Element<'_, Message> {
    let mut content = column![text(format!(
        "{backend} needs a line in your shell configuration so new terminals pick up the selected Node.js version."
    ))]
    .spacing(10);

    if state.shells.is_checking() {
        content = content.push(muted("Checking shell configuration…"));
    } else if state.shells.shells().is_empty() {
        content = content.push(muted("No supported shells were detected."));
    }
    for shell in state.shells.shells() {
        content = content.push(
            row![
                text(shell.shell_type.name()).width(110),
                super::shell::status(shell)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }
    if state.no_shell_can_be_set_up() {
        content = content.push(muted("No shell is set up, but you can finish without one."));
    }
    content.into()
}
