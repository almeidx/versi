use std::path::PathBuf;

use versi_backend::BackendDetection;

pub(crate) async fn detect_fnm() -> BackendDetection {
    let path = which::which("fnm")
        .ok()
        .or_else(|| common_fnm_paths().into_iter().find(|path| path.exists()));
    let version = match &path {
        Some(path) => versi_core::get_cli_version(path, "fnm ").await,
        None => None,
    };

    BackendDetection {
        path,
        version,
        data_dir: detect_fnm_dir(),
    }
}

pub(crate) fn detect_fnm_dir() -> Option<PathBuf> {
    let env_dir = std::env::var("FNM_DIR").ok().map(PathBuf::from);
    select_fnm_dir(env_dir, fnm_dir_candidates())
}

fn select_fnm_dir(env_dir: Option<PathBuf>, candidates: Vec<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = env_dir.filter(|path| path.exists()) {
        return Some(path);
    }

    candidates
        .iter()
        .find(|candidate| candidate.join("node-versions").exists())
        .cloned()
        .or_else(|| candidates.into_iter().find(|candidate| candidate.exists()))
}

fn fnm_dir_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();

    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        paths.push(PathBuf::from(xdg_data).join("fnm"));
    }

    if let Some(home) = dirs::home_dir() {
        paths.push(home.join(".local").join("share").join("fnm"));
        paths.push(home.join(".fnm"));
    }

    if let Some(data_dir) = dirs::data_local_dir() {
        paths.push(data_dir.join("fnm"));
    }

    paths
}

fn common_fnm_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();

    if let Some(home) = dirs::home_dir() {
        paths.push(home.join(".fnm").join("fnm"));
        paths.push(home.join(".local").join("bin").join("fnm"));
        paths.push(home.join(".cargo").join("bin").join("fnm"));

        if cfg!(target_os = "macos") {
            paths.push(PathBuf::from("/opt/homebrew/bin/fnm"));
        }

        if cfg!(unix) {
            paths.push(PathBuf::from("/usr/local/bin/fnm"));
            paths.push(PathBuf::from("/usr/bin/fnm"));
        }

        if cfg!(windows)
            && let Some(local_app_data) = dirs::data_local_dir()
        {
            paths.push(local_app_data.join("fnm").join("fnm.exe"));
        }
    }

    paths
}

#[cfg(test)]
mod tests {
    use super::select_fnm_dir;

    #[test]
    fn select_fnm_dir_prefers_existing_env_dir() {
        let env_dir = tempfile::tempdir().expect("create env dir");
        let candidate = tempfile::tempdir().expect("create candidate dir");
        std::fs::create_dir_all(candidate.path().join("node-versions"))
            .expect("create node-versions subdir");

        let selected = select_fnm_dir(
            Some(env_dir.path().to_path_buf()),
            vec![candidate.path().to_path_buf()],
        );

        assert_eq!(selected, Some(env_dir.path().to_path_buf()));
    }

    #[test]
    fn select_fnm_dir_prefers_node_versions_candidate() {
        let plain = tempfile::tempdir().expect("create plain candidate");
        let with_versions = tempfile::tempdir().expect("create node-versions candidate");
        std::fs::create_dir_all(with_versions.path().join("node-versions"))
            .expect("create node-versions subdir");

        let selected = select_fnm_dir(
            None,
            vec![
                plain.path().to_path_buf(),
                with_versions.path().to_path_buf(),
            ],
        );

        assert_eq!(selected, Some(with_versions.path().to_path_buf()));
    }

    #[test]
    fn select_fnm_dir_falls_back_to_existing_candidate() {
        let base = tempfile::tempdir().expect("create temp dir");
        let missing_env = base.path().join("missing-env");
        let missing = base.path().join("missing");
        let fallback = base.path().join("fallback");
        std::fs::create_dir(&fallback).expect("create fallback candidate");

        let selected = select_fnm_dir(Some(missing_env), vec![missing, fallback.clone()]);

        assert_eq!(selected, Some(fallback));
    }
}
