//! The Versions page: toolbar with search and quick actions over a table of release lines.

use iced::widget::{
    Space, button, column, container, mouse_area, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Length};
use versi_backend::{InstalledVersion, NodeVersion, RemoteVersion, VersionGroup};

use crate::icon;
use crate::message::Message;
use crate::state::{MainState, MenuTarget, NetworkStatus, Operation};
use crate::{plan, theme, version_query};

use super::widgets::{self, SEMIBOLD, fill, horizontal_line, muted, push};

pub const SEARCH_INPUT_ID: &str = "search-input";

const COL_VERSION: f32 = 150.0;
const COL_DATE: f32 = 90.0;
const COL_ACTIONS: f32 = 190.0;
const ROW_HEIGHT: f32 = 32.0;
const INDENT: f32 = 22.0;

pub fn view(state: &MainState) -> Element<'_, Message> {
    let mut page = column![toolbar(state), horizontal_line()];

    if let Some(notice) = data_notice(state) {
        page = page.push(notice).push(horizontal_line());
    }

    let body: Element<Message> = if state.search_query.trim().is_empty() {
        release_lines(state)
    } else {
        search_results(state)
    };

    page.push(table_header())
        .push(horizontal_line())
        .push(body)
        .height(Length::Fill)
        .into()
}

fn toolbar(state: &MainState) -> Element<'_, Message> {
    let installed = &state.env.installed_versions;
    let idle = state.batch.is_none();

    let updates = plan::updates(installed, &state.available_versions.latest_by_major).len();
    let update_label = if updates > 0 {
        format!("Update All ({updates})")
    } else {
        "Update All".to_string()
    };
    let removable = plan::cleanup(
        installed,
        state.available_versions.schedule.as_ref(),
        true,
        true,
    )
    .len();

    let search = text_input(
        "Search versions: 22, lts, jod, latest…",
        &state.search_query,
    )
    .id(SEARCH_INPUT_ID)
    .on_input(Message::SearchChanged)
    .padding([5, 8])
    .width(Length::Fill)
    .style(theme::input);

    let refresh = if state.refresh_rotation == 0.0 {
        icon::refresh(15.0)
    } else {
        icon::refresh(15.0).rotation(state.refresh_rotation)
    };

    let mut bar = row![container(search).width(300)]
        .spacing(8)
        .align_y(Alignment::Center);

    if !state.search_query.is_empty() {
        bar = bar
            .push(widgets::check(
                "LTS only",
                state.lts_only,
                Some(Message::LtsOnlyToggled),
            ))
            .push(widgets::check(
                "Hide installed",
                state.hide_installed,
                Some(Message::HideInstalledToggled),
            ));
    }

    bar = bar
        .push(fill())
        .push(widgets::tip(
            push(
                update_label,
                (idle && updates > 0).then_some(Message::OpenUpdateAll),
            ),
            "Install the newest release of every installed major",
        ))
        .push(widgets::tip(
            push(
                "Clean Up…",
                (idle && removable > 0).then_some(Message::OpenCleanUp),
            ),
            "Remove older and end-of-life versions",
        ))
        .push(widgets::tip(
            button(refresh)
                .on_press(Message::RefreshEnvironment)
                .padding(6)
                .style(theme::flat_button),
            "Refresh",
        ));

    container(bar).padding([8, 12]).width(Length::Fill).into()
}

/// One strip for everything that went wrong loading remote data.
fn data_notice(state: &MainState) -> Option<Element<'_, Message>> {
    let remote = &state.available_versions;
    let message = match remote.network_status() {
        NetworkStatus::Offline => "Could not load the list of Node.js releases.".to_string(),
        NetworkStatus::Stale => {
            "Could not refresh the list of Node.js releases; showing saved data.".to_string()
        }
        NetworkStatus::Fetching | NetworkStatus::Online => {
            if remote.schedule.is_none() && remote.schedule_fetch.error.is_some() {
                "Release schedule unavailable; end-of-life status may be missing.".to_string()
            } else if remote.security_advisories.is_none() && remote.security_fetch.error.is_some()
            {
                "Security advisories unavailable; vulnerability warnings may be missing."
                    .to_string()
            } else if remote.metadata.is_none() && remote.metadata_fetch.error.is_some() {
                "Release details unavailable; dates may be missing.".to_string()
            } else {
                return None;
            }
        }
    };

    Some(
        container(
            row![
                icon::warning(13.0),
                text(message).size(theme::TEXT_SMALL).width(Length::Fill),
                widgets::link("Retry", Message::RetryRemoteData),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .width(Length::Fill)
        .style(theme::notice_warning)
        .into(),
    )
}

/// The four columns every table row shares.
fn cells<'a>(
    version: impl Into<Element<'a, Message>>,
    status: impl Into<Element<'a, Message>>,
    date: impl Into<Element<'a, Message>>,
    actions: impl Into<Element<'a, Message>>,
) -> iced::widget::Row<'a, Message> {
    row![
        container(version).width(COL_VERSION),
        container(status).width(Length::Fill).clip(true),
        container(date).width(COL_DATE),
        container(actions)
            .width(COL_ACTIONS)
            .align_x(Alignment::End),
    ]
    .spacing(12)
    .padding([0, 12])
    .height(ROW_HEIGHT)
    .align_y(Alignment::Center)
}

fn table_header<'a>() -> Element<'a, Message> {
    let title = |label: &'a str| text(label).size(theme::TEXT_TINY).style(theme::muted);
    container(
        cells(
            title("Version"),
            title("Status"),
            title("Released"),
            Space::new(),
        )
        .height(24),
    )
    .style(theme::chrome)
    .into()
}

fn section(label: &str) -> Element<'_, Message> {
    container(
        text(label)
            .size(theme::TEXT_TINY)
            .font(SEMIBOLD)
            .style(theme::muted),
    )
    .padding(iced::Padding::from([4, 12]).top(10))
    .into()
}

fn scroll(rows: iced::widget::Column<'_, Message>) -> Element<'_, Message> {
    scrollable(
        rows.width(Length::Fill)
            .padding(iced::Padding::ZERO.bottom(12)),
    )
    .style(theme::scroll)
    .height(Length::Fill)
    .into()
}

fn release_lines(state: &MainState) -> Element<'_, Message> {
    let env = &state.env;
    let remote = &state.available_versions;

    if env.loading && env.installed_versions.is_empty() {
        return iced::widget::center(muted("Loading installed versions…")).into();
    }
    if let Some(error) = &env.error {
        return iced::widget::center(
            column![
                text("Could not load installed versions"),
                muted(error.to_string()),
                push("Retry", Some(Message::RefreshEnvironment)),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .padding(24)
        .into();
    }

    let mut rows = column![section("INSTALLED")];
    if env.version_groups.is_empty() {
        rows = rows.push(
            container(muted(
                "Nothing installed yet. Install a release line below, or search for a specific version.",
            ))
            .padding([6, 12]),
        );
    }
    for group in &env.version_groups {
        rows = rows.push(group_row(state, group));
        if group.is_expanded {
            for version in &group.versions {
                rows = rows.push(installed_row(state, version));
            }
        }
    }
    if state.backend.capabilities().single_version && !env.version_groups.is_empty() {
        rows = rows.push(
            container(muted(format!(
                "{} keeps a single global Node.js version. Installing another one replaces it.",
                state.backend_name
            )))
            .padding([6, 12]),
        );
    }

    let installable = plan::installable_lines(
        &env.installed_versions,
        &remote.latest_by_major,
        remote.schedule.as_ref(),
    );
    if !installable.is_empty() {
        rows = rows.push(section("AVAILABLE"));
        for latest in installable {
            rows = rows.push(installable_row(state, latest));
        }
    }

    scroll(rows)
}

/// "LTS · Jod", "Current", "End-of-life", …
fn line_status<'a>(state: &MainState, major: u32) -> Element<'a, Message> {
    let schedule = state.available_versions.schedule.as_ref();
    let phase = plan::phase(schedule, major);
    let codename = schedule
        .and_then(|schedule| schedule.versions.get(&major))
        .and_then(|line| line.codename.as_deref());
    let label = match (phase, codename) {
        (Some(phase @ (plan::Phase::Lts | plan::Phase::Maintenance)), Some(codename)) => {
            format!("{} · {codename}", phase.label())
        }
        (Some(phase), _) => phase.label().to_string(),
        (None, _) => String::new(),
    };
    let label = text(label).size(theme::TEXT_SMALL);
    if phase == Some(plan::Phase::EndOfLife) {
        label.style(theme::warning_text).into()
    } else {
        label.style(theme::muted).into()
    }
}

fn group_row<'a>(state: &'a MainState, group: &'a VersionGroup) -> Element<'a, Message> {
    let major = group.major;
    let chevron = if group.is_expanded {
        icon::chevron_down(12.0)
    } else {
        icon::chevron_right(12.0)
    };
    let mut status = row![line_status(state, major)]
        .spacing(10)
        .align_y(Alignment::Center);
    if !group.is_expanded {
        let count = group.versions.len();
        status = status.push(muted(if count == 1 {
            "1 version".to_string()
        } else {
            format!("{count} versions")
        }));
        if group
            .versions
            .iter()
            .any(|version| state.env.default_version == Some(version.version))
        {
            status = status.push(default_marker());
        }
    }

    let update = plan::updates(
        &state.env.installed_versions,
        &state.available_versions.latest_by_major,
    )
    .into_iter()
    .find(|update| update.to.major == major);

    let mut actions = row![].spacing(6).align_y(Alignment::Center);
    if let Some(update) = update {
        actions = actions.push(install_action(
            state,
            update.to,
            format!("Update to {}", update.to),
            Message::UpdateMajor(major),
        ));
    }
    actions = actions.push(
        button(icon::more(14.0))
            .on_press(Message::ShowContextMenu(MenuTarget::Major(major)))
            .padding(5)
            .style(theme::flat_button),
    );

    let line = cells(
        row![chevron, text(format!("Node {major}")).font(SEMIBOLD)]
            .spacing(6)
            .align_y(Alignment::Center),
        status,
        Space::new(),
        actions,
    );

    mouse_area(
        button(line)
            .on_press(Message::VersionGroupToggled { major })
            .padding(0)
            .style(theme::selectable(false)),
    )
    .on_right_press(Message::ShowContextMenu(MenuTarget::Major(major)))
    .into()
}

fn default_marker<'a>() -> Element<'a, Message> {
    row![
        icon::check(12.0).style(theme::icon_accent),
        text("Default")
            .size(theme::TEXT_SMALL)
            .style(theme::accent_text),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

fn release_date(state: &MainState, version: NodeVersion) -> Element<'_, Message> {
    let date = state
        .available_versions
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get(&version.to_string()))
        .map_or("", |meta| meta.date.as_str());
    muted(date).into()
}

/// A selectable row for one concrete version, with its context menu.
fn version_row<'a>(
    state: &MainState,
    version: NodeVersion,
    line: iced::widget::Row<'a, Message>,
) -> Element<'a, Message> {
    mouse_area(
        button(line)
            .on_press(Message::SelectVersion(version))
            .padding(0)
            .style(theme::selectable(state.selected == Some(version))),
    )
    .on_right_press(Message::ShowContextMenu(MenuTarget::Version(version)))
    .into()
}

fn installed_row<'a>(
    state: &'a MainState,
    installed: &'a InstalledVersion,
) -> Element<'a, Message> {
    let version = installed.version;
    let is_default = state.env.default_version == Some(version);

    let mut status = row![].spacing(10).align_y(Alignment::Center);
    if is_default {
        status = status.push(default_marker());
    }
    let advisories = state
        .security_findings
        .get(&version)
        .map_or(0, |finding| finding.advisory_ids.len());
    if advisories > 0 {
        status = status.push(
            row![
                icon::warning(12.0),
                muted(if advisories == 1 {
                    "1 known vulnerability".to_string()
                } else {
                    format!("{advisories} known vulnerabilities")
                }),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }

    let queue = &state.operation_queue;
    let actions: Element<Message> = match queue.active_operation_for(version) {
        Some(Operation::Uninstall { .. }) => muted("Uninstalling…").into(),
        Some(Operation::SetDefault { .. }) => muted("Setting default…").into(),
        Some(Operation::Install { .. }) => muted("Installing…").into(),
        None if queue.has_pending_for_version(version) => muted("Queued").into(),
        None => {
            let mut buttons = row![].spacing(6);
            if !is_default {
                buttons = buttons.push(push("Set Default", Some(Message::SetDefault(version))));
            }
            buttons
                .push(push("Uninstall", Some(Message::RequestUninstall(version))))
                .into()
        }
    };

    version_row(
        state,
        version,
        cells(
            row![Space::new().width(INDENT), text(version.to_string())],
            status,
            release_date(state, version),
            actions,
        ),
    )
}

/// An install button, or the progress of the install it started.
fn install_action<'a>(
    state: &MainState,
    version: NodeVersion,
    label: String,
    message: Message,
) -> Element<'a, Message> {
    let queue = &state.operation_queue;
    if queue.has_active_install(version) {
        muted(format!(
            "Installing — {}",
            super::install_progress_text(state.install_progress.get(&version))
        ))
        .into()
    } else if queue.has_pending_for_version(version) {
        muted("Queued").into()
    } else {
        push(label, Some(message)).into()
    }
}

fn installable_row(state: &MainState, latest: NodeVersion) -> Element<'_, Message> {
    mouse_area(cells(
        text(format!("Node {}", latest.major)).font(SEMIBOLD),
        line_status(state, latest.major),
        release_date(state, latest),
        install_action(
            state,
            latest,
            format!("Install {latest}"),
            Message::StartInstall(latest),
        ),
    ))
    .on_right_press(Message::ShowContextMenu(MenuTarget::Version(latest)))
    .into()
}

fn search_results(state: &MainState) -> Element<'_, Message> {
    let remote = &state.available_versions;
    let results: Vec<&RemoteVersion> = version_query::search(&remote.versions, &state.search_query)
        .into_iter()
        .filter(|version| !state.lts_only || version.lts_codename.is_some())
        .filter(|version| {
            !state.hide_installed || !state.env.installed_set.contains(&version.version)
        })
        .collect();

    if results.is_empty() {
        let message = if remote.versions.is_empty() {
            "The list of Node.js releases is not loaded yet."
        } else {
            "No versions match your search."
        };
        return iced::widget::center(muted(message)).into();
    }

    scroll(column(
        results
            .into_iter()
            .map(|version| search_row(state, version)),
    ))
}

fn search_row<'a>(state: &'a MainState, remote: &'a RemoteVersion) -> Element<'a, Message> {
    let version = remote.version;
    let is_security_release = state
        .available_versions
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get(&version.to_string()))
        .is_some_and(|meta| meta.security);

    let mut status = row![line_status(state, version.major)]
        .spacing(10)
        .align_y(Alignment::Center);
    if is_security_release {
        status = status.push(muted("Security release"));
    }
    if state.env.default_version == Some(version) {
        status = status.push(default_marker());
    }

    let actions: Element<Message> = if state.env.installed_set.contains(&version) {
        row![
            icon::check(12.0).style(theme::icon_success),
            text("Installed")
                .size(theme::TEXT_SMALL)
                .style(theme::success_text),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    } else {
        install_action(
            state,
            version,
            "Install".to_string(),
            Message::StartInstall(version),
        )
    };

    version_row(
        state,
        version,
        cells(
            text(version.to_string()),
            status,
            release_date(state, version),
            actions,
        ),
    )
}
