use std::path::PathBuf;

use versi_backend::BackendDetection;

/// The first pnpm release with `pnpm runtime`.
const MIN_MAJOR: u32 = 11;

/// Detect pnpm, reporting its binary as `path` and `PNPM_HOME` as `data_dir`.
/// A pnpm too old for `pnpm runtime` counts as not installed.
pub(crate) async fn detect_pnpm() -> BackendDetection {
    let home = pnpm_home();
    let Some(path) = which::which("pnpm").ok().or_else(|| {
        // A desktop-launched process does not get the PATH entry from the shell config.
        home.iter()
            .flat_map(|home| [home.join("bin").join("pnpm"), home.join("pnpm")])
            .find(|path| path.is_file())
    }) else {
        return BackendDetection::default();
    };

    let version = versi_core::get_cli_version(&path, "").await;
    let major = version
        .as_deref()
        .and_then(|version| version.split('.').next()?.parse::<u32>().ok());
    if major.is_some_and(|major| major < MIN_MAJOR) {
        log::info!(
            "Ignoring pnpm {version:?} at {}: `pnpm runtime` needs pnpm {MIN_MAJOR} or later",
            path.display()
        );
        return BackendDetection::default();
    }

    BackendDetection {
        path: Some(path),
        version,
        data_dir: home,
    }
}

/// `PNPM_HOME`, or the directory pnpm uses when it is not set.
pub(crate) fn pnpm_home() -> Option<PathBuf> {
    std::env::var_os("PNPM_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            if cfg!(target_os = "macos") {
                dirs::home_dir().map(|home| home.join("Library").join("pnpm"))
            } else {
                dirs::data_dir().map(|data| data.join("pnpm"))
            }
        })
}
