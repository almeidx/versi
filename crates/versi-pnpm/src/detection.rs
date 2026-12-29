use std::path::{Path, PathBuf};

use versi_backend::env_dir;

/// The pnpm binaries: the one on `PATH`, then those in pnpm's `home`, as a desktop-launched
/// process does not get the `PATH` entry from the shell config.
pub(crate) fn find_pnpm(home: Option<&Path>) -> Vec<PathBuf> {
    let in_home = home
        .into_iter()
        .flat_map(|home| [home.join("bin").join("pnpm"), home.join("pnpm")])
        .filter(|path| path.is_file());
    which::which("pnpm").into_iter().chain(in_home).collect()
}

/// `PNPM_HOME`, or the directory pnpm uses when it is not set.
pub(crate) fn pnpm_home() -> Option<PathBuf> {
    env_dir("PNPM_HOME")
        .or_else(|| env_dir("XDG_DATA_HOME").map(|data| data.join("pnpm")))
        .or_else(|| {
            if cfg!(target_os = "macos") {
                dirs::home_dir().map(|home| home.join("Library").join("pnpm"))
            } else {
                dirs::data_dir().map(|data| data.join("pnpm"))
            }
        })
}
