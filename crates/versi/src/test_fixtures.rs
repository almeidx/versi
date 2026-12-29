use std::collections::HashMap;

use chrono::NaiveDate;
use versi_core::{ReleaseSchedule, SecurityAdvisory};

use crate::backend_kind::BackendKind;
use crate::state::MainState;

/// The date the fixtures count as today: Node 22 is an LTS line, not yet in maintenance.
pub fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 6, 1).expect("valid date")
}

/// A main state for fnm with nothing loaded.
pub fn main_state() -> MainState {
    main_state_for(BackendKind::Fnm)
}

/// A main state for `kind` with nothing loaded.
pub fn main_state_for(kind: BackendKind) -> MainState {
    let backend = versi_backend::DetectedBackend {
        version: None,
        manager: kind.provider().default_manager(),
    };
    MainState::new(kind, backend, vec![kind], today())
}

pub fn schedule_with_eol_major(eol_major: u32) -> ReleaseSchedule {
    serde_json::from_value(serde_json::json!({
        "versions": {
            format!("{eol_major}"): { "end": "2021-01-01" },
            "22": { "lts": "2024-10-29", "maintenance": "2026-10-20", "end": "2027-04-30", "codename": "Jod" }
        }
    }))
    .expect("schedule fixture should deserialize")
}

pub fn installed(version: &str, is_default: bool) -> versi_backend::InstalledVersion {
    versi_backend::InstalledVersion {
        version: version.parse().expect("test version should parse"),
        is_default,
    }
}

pub fn remote(version: &str, lts_codename: Option<&str>) -> versi_backend::RemoteVersion {
    versi_backend::RemoteVersion {
        version: version.parse().expect("test version should parse"),
        lts_codename: lts_codename.map(str::to_string),
    }
}

/// The advisory index with one advisory, id `163`, for every platform.
pub fn advisories(vulnerable: &str, patched: &str) -> HashMap<String, SecurityAdvisory> {
    HashMap::from([(
        "163".to_string(),
        SecurityAdvisory {
            cve: vec!["CVE-2099-0001".to_string()],
            vulnerable: vulnerable.to_string(),
            patched: patched.to_string(),
            severity: String::new(),
            reference: String::new(),
            description: String::new(),
            affected_environments: vec!["all".to_string()],
        },
    )])
}
