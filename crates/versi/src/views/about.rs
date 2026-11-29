//! The About page.

use iced::Element;
use iced::widget::{column, row, text};

use crate::message::Message;
use crate::state::MainState;

use super::widgets::{self, external_link, heading, muted};

pub fn view(state: &MainState) -> Element<'_, Message> {
    let detected = state
        .detected_backends
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");

    widgets::page(
        "About",
        column![
            column![
                heading("Versi").size(22),
                muted(format!("Version {}", env!("CARGO_PKG_VERSION"))),
                text("A native GUI for managing Node.js versions."),
            ]
            .spacing(4),
            row![
                external_link("GitHub", "https://github.com/almeidx/versi"),
                external_link("Releases", "https://github.com/almeidx/versi/releases"),
                external_link(
                    "License (GPL-3.0-only)",
                    "https://github.com/almeidx/versi/blob/main/LICENSE"
                ),
            ]
            .spacing(16),
            column![
                heading("Version managers"),
                text(format!(
                    "Versi drives a version manager installed on your system. Using {}; detected: {detected}.",
                    state.backend_name
                )),
                row![
                    external_link("fnm", "https://github.com/Schniz/fnm"),
                    external_link("nvm", "https://github.com/nvm-sh/nvm"),
                    external_link("pnpm", "https://github.com/pnpm/pnpm"),
                ]
                .spacing(16),
            ]
            .spacing(6),
            widgets::link("Keyboard shortcuts", Message::ShowKeyboardShortcuts),
        ]
        .spacing(20)
        .max_width(560),
    )
}
