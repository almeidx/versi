//! Modal dialogs: quick-action confirmations, version details and the shortcut list.

use iced::widget::{center, column, container, mouse_area, opaque, row, scrollable, text};
use iced::{Alignment, Element, Length};
use versi_backend::NodeVersion;

use crate::format::count;
use crate::message::Message;
use crate::shortcuts::SHORTCUTS;
use crate::state::{MainState, Modal};
use crate::{plan, theme};

use super::widgets::{self, dialog_button, fill, gap, heading, muted};

pub fn view<'a>(state: &'a MainState, modal: &'a Modal) -> Element<'a, Message> {
    let content = match modal {
        Modal::UpdateAll { remove_old } => update_all(state, *remove_old),
        Modal::CleanUp { older, end_of_life } => clean_up(state, *older, *end_of_life),
        Modal::ConfirmRemove { title, versions } => confirm_remove(state, title, versions),
        Modal::VersionDetail(version) => version_detail(state, *version),
        Modal::KeyboardShortcuts => keyboard_shortcuts(),
    };

    let dialog = container(content)
        .padding(20)
        .width(theme::DIALOG_WIDTH)
        .style(theme::dialog);

    opaque(
        mouse_area(center(opaque(dialog)).padding(24).style(theme::backdrop))
            .on_press(Message::Dismiss),
    )
}

fn title<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    heading(label).size(theme::TEXT_TITLE).into()
}

fn buttons(confirm: iced::widget::Button<'_, Message>) -> Element<'_, Message> {
    row![
        fill(),
        dialog_button("Cancel", Some(Message::Dismiss), theme::push),
        confirm,
    ]
    .spacing(8)
    .into()
}

fn list(lines: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    container(
        scrollable(
            column(lines)
                .spacing(4)
                .padding([8, 10])
                .width(Length::Fill),
        )
        .style(theme::scroll),
    )
    .max_height(180)
    .style(theme::well)
    .into()
}

fn version_lines<'a>(versions: &[NodeVersion]) -> Vec<Element<'a, Message>> {
    versions
        .iter()
        .map(|version| text(version.to_string()).size(theme::TEXT_SMALL).into())
        .collect()
}

/// What makes `version`, one of `MainState::possible_defaults`, worth keeping.
fn default_role(state: &MainState, version: NodeVersion) -> &'static str {
    let shown = state.env.default_version == Some(version);
    let unconfirmed = &state.env.unconfirmed_defaults;
    if unconfirmed.contains(&version) || (shown && !unconfirmed.is_empty()) {
        "possibly the default version"
    } else if shown {
        "the default version"
    } else {
        "about to become the default version"
    }
}

fn update_all(state: &MainState, remove_old: bool) -> Element<'_, Message> {
    let updates = &state.updates;
    let steps = state.update_steps(updates, remove_old);

    let lines = updates
        .iter()
        .map(|update| {
            row![
                text(format!("Node {}", update.to.major))
                    .size(theme::TEXT_SMALL)
                    .width(70),
                muted(format!("{} \u{2192}", update.from)),
                text(update.to.to_string()).size(theme::TEXT_SMALL),
            ]
            .spacing(6)
            .into()
        })
        .collect();

    let mut content = column![
        title("Update all release lines?"),
        text("The newest release of each installed major will be installed:"),
        list(lines),
    ]
    .spacing(10);

    let new_default = steps.iter().find_map(|step| match step {
        crate::state::Operation::SetDefault { version } => Some(*version),
        _ => None,
    });
    if let Some(version) = new_default {
        content = content.push(muted(format!("The default version becomes {version}.")));
    }

    content = content.push(widgets::check(
        "Remove the versions they replace",
        remove_old,
        Some(Message::UpdateAllRemoveOldToggled),
    ));
    if remove_old {
        let removed: Vec<String> = steps
            .iter()
            .filter_map(|step| match step {
                crate::state::Operation::Uninstall { version } => Some(version.to_string()),
                _ => None,
            })
            .collect();
        content = content.push(muted(if removed.is_empty() {
            "Nothing to remove.".to_string()
        } else {
            format!("Removes {}.", removed.join(", "))
        }));
    }

    content
        .push(gap(4.0))
        .push(buttons(dialog_button(
            format!("Update {}", count(updates.len(), "version", "versions")),
            (!updates.is_empty()).then_some(Message::ConfirmUpdateAll),
            theme::primary,
        )))
        .into()
}

fn clean_up(state: &MainState, older: bool, end_of_life: bool) -> Element<'_, Message> {
    let versions = state.cleanup(older, end_of_life);

    let mut content = column![
        title("Clean up installed versions"),
        widgets::check(
            "Older versions (keep the newest of each major)",
            older,
            Some(Message::CleanUpOlderToggled),
        ),
        widgets::check(
            "End-of-life versions",
            end_of_life,
            Some(Message::CleanUpEndOfLifeToggled),
        ),
    ]
    .spacing(10);

    if versions.is_empty() {
        content = content.push(muted("Nothing to remove."));
    } else {
        content = content
            .push(text(format!(
                "Removes {}:",
                count(versions.len(), "version", "versions")
            )))
            .push(list(version_lines(&versions)));
    }
    let defaults = state.possible_defaults();
    let kept: Vec<String> = state
        .env
        .installed_versions
        .iter()
        .map(|installed| installed.version)
        .filter(|version| defaults.contains(version))
        .map(|version| format!("{version} ({})", default_role(state, version)))
        .collect();
    if !kept.is_empty() {
        content = content.push(muted(format!("Always kept: {}.", kept.join(", "))));
    }

    content
        .push(gap(4.0))
        .push(buttons(dialog_button(
            format!("Remove {}", count(versions.len(), "version", "versions")),
            (!versions.is_empty()).then_some(Message::ConfirmCleanUp),
            theme::destructive,
        )))
        .into()
}

fn confirm_remove<'a>(
    state: &MainState,
    heading: &'a str,
    versions: &[NodeVersion],
) -> Element<'a, Message> {
    let mut content = column![title(heading)].spacing(10);
    let defaults = state.possible_defaults();
    let named: Vec<String> = versions
        .iter()
        .filter(|version| defaults.contains(version))
        .map(|version| format!("{version} is {}.", default_role(state, *version)))
        .collect();
    if !named.is_empty() {
        let leaves = if defaults.len() > 1 {
            "can leave"
        } else {
            "leaves"
        };
        content = content.push(text(format!(
            "{} This {leaves} no default set.",
            named.join(" ")
        )));
    }
    content
        .push(list(version_lines(versions)))
        .push(gap(4.0))
        .push(buttons(dialog_button(
            format!("Remove {}", count(versions.len(), "version", "versions")),
            Some(Message::ConfirmRemove),
            theme::destructive,
        )))
        .into()
}

fn version_detail(state: &MainState, version: NodeVersion) -> Element<'_, Message> {
    let remote = &state.available_versions;
    let meta = remote.meta(version);

    let fact = |label: &'static str, value: String| -> Element<'_, Message> {
        row![muted(label).width(80), text(value).size(theme::TEXT_SMALL)].into()
    };

    let mut facts = column![].spacing(4);
    if let Some(codename) = remote.lts_codename(version) {
        facts = facts.push(fact("LTS", codename.to_string()));
    }
    if let Some(phase) = plan::phase(remote.schedule.as_ref(), version.major, state.today) {
        facts = facts.push(fact("Release line", phase.label().to_string()));
    }
    if let Some(meta) = meta {
        facts = facts.push(fact("Released", meta.date.clone()));
        if meta.security {
            facts = facts.push(fact("Type", "Security release".to_string()));
        }
        for (label, value) in [
            ("npm", &meta.npm),
            ("V8", &meta.v8),
            ("OpenSSL", &meta.openssl),
        ] {
            if let Some(value) = value {
                facts = facts.push(fact(label, value.clone()));
            }
        }
    }

    let mut content = column![title(format!("Node {version}")), facts].spacing(12);

    if let Some(finding) = state.security_findings.get(&version) {
        let mut section = column![heading("Security").style(theme::danger_text)].spacing(8);
        if finding.is_eol {
            section = section.push(
                text("This release line is end-of-life and no longer receives security fixes.")
                    .size(theme::TEXT_SMALL)
                    .style(theme::warning_text),
            );
        }
        for id in &finding.advisory_ids {
            let advisory = remote
                .security_advisories
                .as_ref()
                .and_then(|advisories| advisories.get(id));
            section = section.push(advisory_view(id, advisory));
        }
        content = content.push(
            container(scrollable(section.width(Length::Fill)).style(theme::scroll)).max_height(260),
        );
    }

    content
        .push(gap(4.0))
        .push(
            row![
                widgets::link("Open changelog", Message::OpenChangelog(version)),
                fill(),
                dialog_button("Close", Some(Message::Dismiss), theme::push),
            ]
            .align_y(Alignment::Center),
        )
        .into()
}

fn advisory_view<'a>(
    id: &'a str,
    advisory: Option<&'a versi_core::SecurityAdvisory>,
) -> Element<'a, Message> {
    let Some(advisory) = advisory else {
        return text(format!("NSWG-COR-{id}"))
            .size(theme::TEXT_SMALL)
            .into();
    };

    let name = if advisory.cve.is_empty() {
        format!("NSWG-COR-{id}")
    } else {
        advisory.cve.join(", ")
    };
    let name = if advisory.severity.is_empty() {
        name
    } else {
        format!("{name} ({})", advisory.severity)
    };

    let mut lines = column![text(name).size(theme::TEXT_SMALL).font(widgets::SEMIBOLD)].spacing(2);
    if !advisory.description.is_empty() {
        lines = lines.push(text(&advisory.description).size(theme::TEXT_SMALL));
    }
    if !advisory.patched.is_empty() {
        lines = lines.push(muted(format!("Fixed in {}", advisory.patched)));
    }
    if !advisory.reference.is_empty() {
        lines = lines.push(widgets::external_link("Advisory", &advisory.reference));
    }
    lines.into()
}

fn keyboard_shortcuts<'a>() -> Element<'a, Message> {
    let rows = SHORTCUTS.iter().filter_map(|shortcut| {
        let description = shortcut.description?;
        Some(
            row![
                container(
                    container(text(shortcut.trigger.label()).size(theme::TEXT_SMALL))
                        .padding([1, 6])
                        .style(theme::key_cap)
                )
                .width(90),
                text(description),
            ]
            .align_y(Alignment::Center)
            .into(),
        )
    });

    column![
        title("Keyboard shortcuts"),
        column(rows).spacing(6),
        gap(4.0),
        row![
            fill(),
            dialog_button("Close", Some(Message::Dismiss), theme::push)
        ],
    ]
    .spacing(12)
    .into()
}
