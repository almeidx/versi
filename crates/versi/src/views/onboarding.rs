//! First-run setup: pick a version manager, install it, hook it into the shell.

use iced::widget::{button, center, column, container, row, text};
use iced::{Alignment, Element, Length};

use crate::backend_kind::BackendKind;
use crate::icon;
use crate::message::Message;
use crate::state::{OnboardingState, OnboardingStep, ShellConfigStatus};
use crate::theme;

use super::widgets::{fill, heading, horizontal_line, muted, push};

pub fn view(state: &OnboardingState, backend: BackendKind) -> Element<'_, Message> {
    let has_choice = state.available_backends.len() > 1;
    let steps: &[OnboardingStep] = if has_choice {
        &[
            OnboardingStep::Welcome,
            OnboardingStep::SelectBackend,
            OnboardingStep::InstallBackend,
            OnboardingStep::ConfigureShell,
        ]
    } else {
        &[
            OnboardingStep::Welcome,
            OnboardingStep::InstallBackend,
            OnboardingStep::ConfigureShell,
        ]
    };
    let position = steps
        .iter()
        .position(|step| *step == state.step)
        .unwrap_or(0)
        + 1;

    let (title, body): (String, Element<Message>) = match state.step {
        OnboardingStep::Welcome => (
            "Welcome to Versi".to_string(),
            column![
                text("Versi manages your Node.js versions through a version manager installed on your system."),
                text(format!("The next steps set up {backend}.")),
            ]
            .spacing(8)
            .into(),
        ),
        OnboardingStep::SelectBackend => ("Choose a version manager".to_string(), select_backend(state)),
        OnboardingStep::InstallBackend => (format!("Install {backend}"), install_backend(state, backend)),
        OnboardingStep::ConfigureShell => ("Set up your shell".to_string(), configure_shell(state, backend)),
    };

    let can_continue = match state.step {
        OnboardingStep::Welcome => true,
        OnboardingStep::SelectBackend => state.selected_backend.is_some(),
        OnboardingStep::InstallBackend => {
            !state.backend_installing
                && !state.confirming_unsafe_install
                && state.install_error.is_none()
        }
        OnboardingStep::ConfigureShell => {
            state.detected_shells.iter().any(|shell| shell.configured)
        }
    };
    let (next_label, next_message) = if state.step == OnboardingStep::ConfigureShell {
        ("Finish", Message::OnboardingComplete)
    } else {
        ("Continue", Message::OnboardingNext)
    };

    let footer = row![
        muted(format!("Step {position} of {}", steps.len())),
        fill(),
        push(
            "Back",
            (state.step != OnboardingStep::Welcome).then_some(Message::OnboardingBack),
        )
        .padding([6, 14]),
        button(text(next_label).size(theme::TEXT_SMALL))
            .on_press_maybe(can_continue.then_some(next_message))
            .padding([6, 14])
            .style(theme::primary),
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

fn select_backend(state: &OnboardingState) -> Element<'_, Message> {
    let mut options = column![text("Versi can work with any of these:")].spacing(8);
    for backend in &state.available_backends {
        let selected = state.selected_backend == Some(backend.kind);
        let mut label = row![text(backend.display_name)]
            .spacing(8)
            .align_y(Alignment::Center);
        if backend.detected {
            label = label.push(muted("already installed"));
        }
        if selected {
            label = label
                .push(fill())
                .push(icon::check(13.0).style(theme::icon_accent));
        }
        options = options.push(
            button(label)
                .on_press(Message::OnboardingSelectBackend(backend.kind))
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

    if state.backend_installing {
        content = content.push(muted(format!("Installing {backend}…")));
    } else if state.confirming_unsafe_install {
        content = content
            .push(
                text("The installer is downloaded without checksum verification. Continue only if you trust the source.")
                    .style(theme::danger_text),
            )
            .push(
                row![
                    push("Cancel", Some(Message::OnboardingCancelInstallBackend)).padding([6, 14]),
                    button(text("Install Anyway").size(theme::TEXT_SMALL))
                        .on_press(Message::OnboardingConfirmInstallBackend)
                        .padding([6, 14])
                        .style(theme::destructive),
                ]
                .spacing(8),
            );
    } else {
        if let Some(error) = &state.install_error {
            content = content
                .push(text(format!("Installation failed: {error}")).style(theme::danger_text));
        }
        let label = if state.install_error.is_some() {
            "Retry".to_string()
        } else {
            format!("Install {backend}")
        };
        content = content
            .push(
                button(text(label).size(theme::TEXT_SMALL))
                    .on_press(Message::OnboardingInstallBackend)
                    .padding([6, 14])
                    .style(theme::primary),
            )
            .push(muted("Installer downloads are not checksum-verified."));
    }

    content.into()
}

fn configure_shell(state: &OnboardingState, backend: BackendKind) -> Element<'_, Message> {
    let mut content = column![text(format!(
        "{backend} needs a line in your shell configuration so new terminals pick up the selected Node.js version."
    ))]
    .spacing(10);

    if state.detected_shells.is_empty() {
        content = content.push(muted("No supported shells were detected."));
    }
    for shell in &state.detected_shells {
        content = content.push(
            row![text(&shell.shell_name).width(110), shell_status(shell)]
                .spacing(12)
                .align_y(Alignment::Center),
        );
    }
    content.into()
}

fn shell_status(shell: &ShellConfigStatus) -> Element<'_, Message> {
    if shell.configured {
        row![
            icon::check(12.0).style(theme::icon_success),
            text("Configured").style(theme::success_text),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    } else if shell.configuring {
        muted("Configuring…").into()
    } else if let Some(error) = &shell.error {
        text(format!("Failed: {error}"))
            .style(theme::danger_text)
            .into()
    } else if !shell.supported {
        muted("Not available with this version manager").into()
    } else if shell.config_path.is_none() {
        muted("No config file").into()
    } else {
        push(
            "Configure",
            Some(Message::OnboardingConfigureShell(shell.shell_type)),
        )
        .into()
    }
}
