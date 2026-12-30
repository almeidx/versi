//! What the quick actions would do, derived from the installed versions and remote release data.

use std::collections::HashMap;

use chrono::NaiveDate;
use versi_backend::{InstalledVersion, NodeVersion};
use versi_core::ReleaseSchedule;

use crate::state::{Operation, Update};

/// Where a release line is in its life cycle. A line up to Node.js 26 starts as Current, and
/// only an even one goes on to LTS and Maintenance. From Node.js 27 on, every line starts in
/// Alpha and stays LTS until its end of life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Alpha,
    Current,
    Lts,
    Maintenance,
    EndOfLife,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Alpha => "Alpha",
            Self::Current => "Current",
            Self::Lts => "LTS",
            Self::Maintenance => "Maintenance",
            Self::EndOfLife => "End-of-life",
        }
    }
}

/// The phase of a release line on `today`; `None` while the schedule is not loaded or does not
/// know the line.
pub fn phase(schedule: Option<&ReleaseSchedule>, major: u32, today: NaiveDate) -> Option<Phase> {
    let schedule = schedule?;
    if !schedule.is_active(major, today) {
        return Some(Phase::EndOfLife);
    }
    let line = schedule.versions.get(&major)?;
    let date = |date: Option<&String>| {
        date.and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
    };
    let reached = |text: Option<&String>| date(text).is_some_and(|date| date <= today);
    Some(if reached(line.maintenance.as_ref()) {
        Phase::Maintenance
    } else if reached(line.lts.as_ref()) {
        Phase::Lts
    } else if date(line.start.as_ref()).is_some_and(|start| today < start) {
        Phase::Alpha
    } else {
        Phase::Current
    })
}

/// One entry per installed major that has a newer release, newest major first.
pub fn updates(
    installed: &[InstalledVersion],
    latest_by_major: &HashMap<u32, NodeVersion>,
) -> Vec<Update> {
    let mut updates: Vec<Update> = newest_per_major(installed)
        .into_iter()
        .filter_map(|from| {
            let to = *latest_by_major.get(&from.major)?;
            (to > from).then_some(Update { from, to })
        })
        .collect();
    updates.sort_by_key(|update| std::cmp::Reverse(update.to));
    updates
}

/// Installs every update, moves the default along when it was the version being replaced, and
/// optionally uninstalls everything older than the new version in the updated majors.
/// `defaults` is `MainState::possible_defaults`: the last one is what moves along, and any other
/// stays installed. A default already on its way to the new version still counts as moving, so
/// that asking for the same update twice plans the same steps.
pub fn update_steps(
    installed: &[InstalledVersion],
    defaults: &[NodeVersion],
    updates: &[Update],
    remove_old: bool,
) -> Vec<Operation> {
    let mut steps: Vec<Operation> = updates
        .iter()
        .map(|update| Operation::Install { version: update.to })
        .collect();

    let moved_default = updates.iter().find(|update| {
        defaults
            .last()
            .is_some_and(|default| *default == update.from || *default == update.to)
    });
    if let Some(update) = moved_default {
        steps.push(Operation::SetDefault { version: update.to });
    }

    if remove_old {
        let keeps_default = |version: &NodeVersion| {
            defaults.contains(version) && moved_default.is_none_or(|update| update.from != *version)
        };
        steps.extend(
            installed
                .iter()
                .map(|version| version.version)
                .filter(|version| {
                    updates
                        .iter()
                        .any(|update| update.to.major == version.major)
                        && !keeps_default(version)
                })
                .map(|version| Operation::Uninstall { version }),
        );
    }

    steps
}

/// Installed versions "Clean Up" would remove on `today`, newest first. `defaults`, which is
/// `MainState::possible_defaults`, always stay.
pub fn cleanup(
    installed: &[InstalledVersion],
    defaults: &[NodeVersion],
    schedule: Option<&ReleaseSchedule>,
    today: NaiveDate,
    older: bool,
    end_of_life: bool,
) -> Vec<NodeVersion> {
    let newest = newest_per_major(installed);
    let mut versions: Vec<NodeVersion> = installed
        .iter()
        .map(|version| version.version)
        .filter(|version| !defaults.contains(version))
        .filter(|version| {
            (older && !newest.contains(version))
                || (end_of_life && phase(schedule, version.major, today) == Some(Phase::EndOfLife))
        })
        .collect();
    versions.sort_by_key(|version| std::cmp::Reverse(*version));
    versions
}

/// Installed versions of `major` other than its newest one, newest first.
pub fn older_in_major(installed: &[InstalledVersion], major: u32) -> Vec<NodeVersion> {
    let mut versions: Vec<NodeVersion> = installed
        .iter()
        .map(|version| version.version)
        .filter(|version| version.major == major)
        .collect();
    versions.sort_by_key(|version| std::cmp::Reverse(*version));
    versions.into_iter().skip(1).collect()
}

/// Release lines supported on `today` with nothing installed, newest first, as the version to
/// install. For a line that has only alpha releases so far, that is its newest alpha.
pub fn installable_lines(
    installed: &[InstalledVersion],
    latest_by_major: &HashMap<u32, NodeVersion>,
    schedule: Option<&ReleaseSchedule>,
    today: NaiveDate,
) -> Vec<NodeVersion> {
    /// Without a schedule there is no telling which lines are supported; offer the newest few.
    const LINES_WITHOUT_SCHEDULE: usize = 3;

    let mut lines: Vec<NodeVersion> = latest_by_major
        .values()
        .copied()
        .filter(|latest| {
            !installed
                .iter()
                .any(|version| version.version.major == latest.major)
        })
        .collect();
    lines.sort_by_key(|version| std::cmp::Reverse(*version));

    if schedule.is_some() {
        lines.retain(|latest| phase(schedule, latest.major, today) != Some(Phase::EndOfLife));
    } else {
        lines.truncate(LINES_WITHOUT_SCHEDULE);
    }
    lines
}

fn newest_per_major(installed: &[InstalledVersion]) -> Vec<NodeVersion> {
    let mut newest: HashMap<u32, NodeVersion> = HashMap::new();
    for version in installed {
        newest
            .entry(version.version.major)
            .and_modify(|current| *current = (*current).max(version.version))
            .or_insert(version.version);
    }
    newest.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{installed, schedule_with_eol_major, today};

    fn version(text: &str) -> NodeVersion {
        text.parse().expect("test version should parse")
    }

    fn latest(versions: &[&str]) -> HashMap<u32, NodeVersion> {
        versions
            .iter()
            .map(|text| version(text))
            .map(|version| (version.major, version))
            .collect()
    }

    #[test]
    fn a_release_line_moves_from_current_through_lts_and_maintenance_to_end_of_life() {
        let schedule = schedule_with_eol_major(16);
        let on = |year, month, day| {
            let date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
            phase(Some(&schedule), 22, date)
        };

        assert_eq!(on(2024, 10, 28), Some(Phase::Current));
        assert_eq!(on(2024, 10, 29), Some(Phase::Lts));
        assert_eq!(on(2026, 10, 20), Some(Phase::Maintenance));
        assert_eq!(on(2027, 4, 30), Some(Phase::EndOfLife));
        assert_eq!(phase(None, 22, today()), None);
    }

    #[test]
    fn a_release_line_from_node_27_on_starts_in_alpha_and_stays_lts_until_end_of_life() {
        let schedule: ReleaseSchedule = serde_json::from_value(serde_json::json!({
            "versions": {
                "27": { "alpha": "2026-10-28", "start": "2027-04-22", "lts": "2027-10-20", "end": "2030-04-30", "codename": "" }
            }
        }))
        .unwrap();
        let on = |year, month, day| {
            let date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
            phase(Some(&schedule), 27, date)
        };

        assert_eq!(on(2027, 4, 21), Some(Phase::Alpha));
        assert_eq!(on(2027, 4, 22), Some(Phase::Current));
        assert_eq!(on(2027, 10, 20), Some(Phase::Lts));
        assert_eq!(on(2030, 4, 29), Some(Phase::Lts));
        assert_eq!(on(2030, 4, 30), Some(Phase::EndOfLife));
    }

    #[test]
    fn updates_compare_newest_installed_of_each_major_with_latest_release() {
        let installed = [
            installed("v22.3.0", false),
            installed("v22.1.0", false),
            installed("v20.11.1", false),
            installed("v18.19.0", false),
        ];

        let updates = updates(&installed, &latest(&["v22.8.0", "v20.11.1", "v18.20.0"]));

        assert_eq!(
            updates,
            vec![
                Update {
                    from: version("v22.3.0"),
                    to: version("v22.8.0")
                },
                Update {
                    from: version("v18.19.0"),
                    to: version("v18.20.0")
                },
            ]
        );
    }

    #[test]
    fn update_steps_move_default_only_when_it_is_the_replaced_version() {
        let updates = [Update {
            from: version("v22.3.0"),
            to: version("v22.8.0"),
        }];

        let following = update_steps(
            &[installed("v22.3.0", true), installed("v22.1.0", false)],
            &[version("v22.3.0")],
            &updates,
            false,
        );
        assert_eq!(
            following,
            vec![
                Operation::Install {
                    version: version("v22.8.0")
                },
                Operation::SetDefault {
                    version: version("v22.8.0")
                },
            ]
        );

        let pinned = update_steps(
            &[installed("v22.3.0", false), installed("v22.1.0", true)],
            &[version("v22.1.0")],
            &updates,
            false,
        );
        assert_eq!(
            pinned,
            vec![Operation::Install {
                version: version("v22.8.0")
            }]
        );
    }

    #[test]
    fn update_steps_remove_old_versions_of_updated_majors_but_keep_a_pinned_default() {
        let installed = [
            installed("v22.3.0", false),
            installed("v22.1.0", true),
            installed("v20.11.1", false),
        ];
        let updates = [Update {
            from: version("v22.3.0"),
            to: version("v22.8.0"),
        }];

        let steps = update_steps(&installed, &[version("v22.1.0")], &updates, true);

        assert_eq!(
            steps,
            vec![
                Operation::Install {
                    version: version("v22.8.0")
                },
                Operation::Uninstall {
                    version: version("v22.3.0")
                },
            ]
        );
    }

    #[test]
    fn cleanup_selects_older_and_end_of_life_versions_but_never_the_default() {
        let installed = [
            installed("v22.3.0", false),
            installed("v22.1.0", false),
            installed("v22.0.0", true),
            installed("v16.20.0", false),
        ];
        let schedule = schedule_with_eol_major(16);
        let cleanup = |older, end_of_life| {
            cleanup(
                &installed,
                &[version("v22.0.0")],
                Some(&schedule),
                today(),
                older,
                end_of_life,
            )
        };

        assert_eq!(cleanup(true, false), vec![version("v22.1.0")]);
        assert_eq!(cleanup(false, true), vec![version("v16.20.0")]);
        assert_eq!(
            cleanup(true, true),
            vec![version("v22.1.0"), version("v16.20.0")]
        );
    }

    #[test]
    fn installable_lines_are_supported_majors_with_nothing_installed() {
        let installed = [installed("v22.3.0", false)];
        let latest = latest(&["v27.0.0-alpha.0.6.0", "v24.1.0", "v22.8.0", "v16.20.2"]);
        let schedule = schedule_with_eol_major(16);

        assert_eq!(
            installable_lines(&installed, &latest, Some(&schedule), today()),
            vec![version("v27.0.0-alpha.0.6.0"), version("v24.1.0")]
        );
    }

    #[test]
    fn an_installed_alpha_updates_to_newer_alphas_and_then_to_the_release() {
        let installed = [installed("v27.0.0-alpha.0.5.0", false)];
        let update_to = |latest_release: &str| {
            updates(&installed, &latest(&[latest_release]))
                .first()
                .map(|update| update.to)
        };

        assert_eq!(
            update_to("v27.0.0-alpha.0.6.0"),
            Some(version("v27.0.0-alpha.0.6.0"))
        );
        assert_eq!(update_to("v27.0.0"), Some(version("v27.0.0")));
        assert_eq!(update_to("v27.0.0-alpha.0.5.0"), None);
    }
}
