use std::collections::HashMap;
use std::time::Duration;

use versi_backend::NodeVersion;

use super::super::test_app;
use crate::error::AppError;
use crate::settings::AppUpdateBehavior;
use crate::test_fixtures::{installed, remote, schedule_with_eol_major};

fn advisories_for(vulnerable: &str) -> HashMap<String, versi_core::SecurityAdvisory> {
    HashMap::from([(
        "163".to_string(),
        versi_core::SecurityAdvisory {
            cve: vec!["CVE-2099-0001".to_string()],
            vulnerable: vulnerable.to_string(),
            patched: "^22.5.0".to_string(),
            severity: String::new(),
            reference: String::new(),
            description: String::new(),
            overview: String::new(),
            affected_environments: vec!["all".to_string()],
        },
    )])
}

#[test]
fn a_newer_fetch_cancels_the_older_one_and_makes_its_response_stale() {
    let mut app = test_app();

    let _ = app.handle_fetch_remote_versions();
    let _ = app.handle_fetch_release_schedule();
    let _ = app.handle_fetch_version_metadata();
    let _ = app.handle_fetch_security_advisories();
    let cache = &app.main_state().available_versions;
    let stale = [
        &cache.remote,
        &cache.schedule_fetch,
        &cache.metadata_fetch,
        &cache.security_fetch,
    ]
    .map(|fetch| (fetch.request_seq, fetch.cancel_token.clone().unwrap()));

    let _ = app.handle_fetch_remote_versions();
    let _ = app.handle_fetch_release_schedule();
    let _ = app.handle_fetch_version_metadata();
    let _ = app.handle_fetch_security_advisories();
    assert!(stale.iter().all(|(_, token)| token.is_cancelled()));

    let [remote_seq, schedule_seq, metadata_seq, security_seq] = stale.map(|(seq, _)| seq);
    app.handle_remote_versions_fetched(remote_seq, Ok(vec![remote("v22.10.0", None)]));
    app.handle_release_schedule_fetched(schedule_seq, Ok(schedule_with_eol_major(16)));
    app.handle_version_metadata_fetched(metadata_seq, Ok(HashMap::new()));
    app.handle_security_advisories_fetched(security_seq, Ok(advisories_for("22.x")));

    let cache = &app.main_state().available_versions;
    assert!(cache.loading, "the newer fetch is still running");
    assert!(cache.versions.is_empty());
    assert!(cache.schedule.is_none());
    assert!(cache.metadata.is_none());
    assert!(cache.security_advisories.is_none());

    app.handle_remote_versions_fetched(remote_seq + 1, Ok(vec![remote("v22.10.0", None)]));
    app.handle_release_schedule_fetched(schedule_seq + 1, Ok(schedule_with_eol_major(16)));
    app.handle_version_metadata_fetched(metadata_seq + 1, Ok(HashMap::new()));
    app.handle_security_advisories_fetched(security_seq + 1, Ok(advisories_for("22.x")));

    let cache = &app.main_state().available_versions;
    assert!(!cache.loading);
    assert_eq!(cache.latest_by_major[&22], NodeVersion::new(22, 10, 0));
    assert!(cache.schedule.is_some());
    assert!(cache.metadata.is_some());
    assert!(cache.security_advisories.is_some());
}

#[test]
fn fetched_schedule_and_advisories_update_the_security_findings() {
    let mut app = test_app();
    app.main_state_mut().env.update_versions(vec![
        installed("v22.3.0", true),
        installed("v16.20.0", false),
    ]);

    let _ = app.handle_fetch_release_schedule();
    app.handle_release_schedule_fetched(1, Ok(schedule_with_eol_major(16)));
    let findings = &app.main_state().security_findings;
    assert_eq!(findings.len(), 1);
    assert!(findings[&NodeVersion::new(16, 20, 0)].is_eol);

    let _ = app.handle_fetch_security_advisories();
    app.handle_security_advisories_fetched(1, Ok(advisories_for("22.x")));
    let findings = &app.main_state().security_findings;
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[&NodeVersion::new(22, 3, 0)].advisory_ids, ["163"]);
}

#[test]
fn failed_fetch_keeps_the_data_and_is_not_retried_at_once() {
    let mut app = test_app();
    let failed = || AppError::version_fetch_failed("test", "offline");

    let _ = app.handle_fetch_remote_versions();
    app.handle_remote_versions_fetched(1, Ok(vec![remote("v22.10.0", None)]));
    let _ = app.handle_fetch_remote_versions();
    app.handle_remote_versions_fetched(2, Err(failed()));
    let _ = app.handle_fetch_security_advisories();
    app.handle_security_advisories_fetched(1, Err(failed()));

    let state = app.main_state();
    let cache = &state.available_versions;
    assert!(!cache.loading);
    assert_eq!(cache.versions.len(), 1);
    assert_eq!(cache.remote.error, Some(failed()));
    assert_eq!(cache.security_fetch.error, Some(failed()));
    assert!(!state.should_check_for_security_advisories(Duration::from_secs(3600)));

    let _ = app.handle_fetch_remote_versions();
    assert!(app.main_state().available_versions.remote.error.is_none());
}

#[test]
fn app_update_result_is_dropped_when_update_checks_were_turned_off() {
    let update = || versi_core::AppUpdate {
        current_version: "0.9.0".to_string(),
        latest_version: "0.9.1".to_string(),
        release_url: "https://example.com/release".to_string(),
        release_notes: None,
        download_url: None,
        download_size: None,
        download_sha256: None,
    };
    let mut app = test_app();

    let _ = app.handle_check_for_app_update();
    assert!(app.main_state().app_update_check_in_flight);
    let _ = app.handle_app_update_checked(Ok(Some(update())));
    assert!(app.main_state().app_update.is_some());

    let _ = app.handle_check_for_app_update();
    app.settings.app_update_behavior = AppUpdateBehavior::DoNotCheck;
    let _ = app.handle_app_update_checked(Ok(Some(update())));
    assert!(app.main_state().app_update.is_none());
    assert!(!app.main_state().app_update_check_in_flight);
}
