use std::path::PathBuf;

/// The directory named by the environment variable `name`. A relative one counts as not set, as
/// the XDG specification asks for: it would be another directory in every process that reads it,
/// and must not end up in a shell config.
#[must_use]
pub fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
}
