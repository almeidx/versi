use std::path::{Path, PathBuf};

/// The pnpm binary: the one on `PATH`, or else the one in pnpm's `home`.
pub(crate) fn find_pnpm(home: Option<&Path>) -> Option<PathBuf> {
    which::which("pnpm").ok().or_else(|| {
        // A desktop-launched process does not get the PATH entry from the shell config.
        let home = home?;
        [home.join("bin").join("pnpm"), home.join("pnpm")]
            .into_iter()
            .find(|path| path.is_file())
    })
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
