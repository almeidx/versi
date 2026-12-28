use std::path::{Path, PathBuf};

/// The fnm binary: the one on `PATH`, or else one where installers put it, as a
/// desktop-launched process does not get the `PATH` entry from the shell config.
pub(crate) fn find_fnm() -> Option<PathBuf> {
    which::which("fnm")
        .ok()
        .or_else(|| installed_fnm(&dirs::home_dir()?, xdg_data_home()))
}

pub(crate) fn find_fnm_dir() -> Option<PathBuf> {
    let env_dir = std::env::var("FNM_DIR").ok().map(PathBuf::from);
    let candidates =
        dirs::home_dir().map_or_else(Vec::new, |home| fnm_dirs(&home, xdg_data_home()));
    select_fnm_dir(env_dir, candidates)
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

/// Where fnm keeps its data unless `FNM_DIR` says otherwise. Its installer puts the binary into
/// one of the same directories, except on macOS, where it uses Homebrew.
fn fnm_dirs(home: &Path, xdg_data_home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = xdg_data_home
        .map(|data| data.join("fnm"))
        .into_iter()
        .collect();
    dirs.push(home.join(".local/share/fnm"));
    dirs.push(home.join(".fnm"));
    if cfg!(target_os = "macos") {
        dirs.push(home.join("Library/Application Support/fnm"));
    }
    dirs
}

fn xdg_data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|data| !data.is_empty())
        .map(PathBuf::from)
}

fn installed_fnm(home: &Path, xdg_data_home: Option<PathBuf>) -> Option<PathBuf> {
    let mut dirs = fnm_dirs(home, xdg_data_home);
    dirs.push(home.join(".local/bin"));
    dirs.push(home.join(".cargo/bin"));
    if cfg!(target_os = "macos") {
        dirs.push("/opt/homebrew/bin".into());
    }
    dirs.push("/usr/local/bin".into());
    dirs.push("/usr/bin".into());

    dirs.into_iter()
        .map(|dir| dir.join("fnm"))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::{installed_fnm, select_fnm_dir};

    #[test]
    fn fnm_is_found_where_its_installer_puts_it() {
        for (dir, xdg_data_home) in [
            (".fnm", None),
            (".local/share/fnm", None),
            ("data/fnm", Some("data")),
        ] {
            let home = tempfile::tempdir().expect("create home");
            let dir = home.path().join(dir);
            std::fs::create_dir_all(&dir).expect("create install dir");
            std::fs::write(dir.join("fnm"), "").expect("write binary");

            let found = installed_fnm(
                home.path(),
                xdg_data_home.map(|data| home.path().join(data)),
            );

            assert_eq!(found, Some(dir.join("fnm")));
        }
    }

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
