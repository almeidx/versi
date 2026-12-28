use std::path::{Path, PathBuf};

/// The pnpm binaries: the one on `PATH`, then those in pnpm's `home`, as a desktop-launched
/// process does not get the `PATH` entry from the shell config.
pub(crate) fn pnpm_binaries(home: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let installed = [home.join("bin").join("pnpm"), home.join("pnpm")];
    which::which("pnpm")
        .into_iter()
        .chain(installed.into_iter().filter(|path| path.is_file()))
}

/// `PNPM_HOME`, or the directory pnpm uses when it is not set.
pub(crate) fn pnpm_home() -> Option<PathBuf> {
    let var = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    var("PNPM_HOME")
        .or_else(|| var("XDG_DATA_HOME").map(|data| data.join("pnpm")))
        .or_else(|| {
            if cfg!(target_os = "macos") {
                dirs::home_dir().map(|home| home.join("Library").join("pnpm"))
            } else {
                dirs::data_dir().map(|data| data.join("pnpm"))
            }
        })
}
