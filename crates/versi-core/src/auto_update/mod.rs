mod apply;
mod download;
mod extract;

use std::path::Path;

use log::info;
use thiserror::Error;
use tokio::sync::mpsc;

pub use apply::{RESTARTED_ARG, cleanup_leftovers, restart_app};

use crate::update::UpdateDownload;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateProgress {
    Downloading { downloaded: u64, total: u64 },
    Extracting,
    Applying,
}

#[derive(Debug, Error)]
pub enum AutoUpdateError {
    #[error("{context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: std::io::Error,
    },
    #[error("{context}: {source}")]
    Http {
        context: &'static str,
        #[source]
        source: reqwest::Error,
    },
    #[error("{context}: {source}")]
    Zip {
        context: &'static str,
        #[source]
        source: zip::result::ZipError,
    },
    #[error("{0}")]
    Invalid(String),
}

impl AutoUpdateError {
    pub(crate) fn io(context: &'static str, source: std::io::Error) -> Self {
        Self::Io { context, source }
    }

    pub(crate) fn io_with_path(
        context: &'static str,
        path: &Path,
        source: &std::io::Error,
    ) -> Self {
        Self::io(
            context,
            std::io::Error::new(source.kind(), format!("{}: {source}", path.display())),
        )
    }
}

/// Names the temporary directories of an update, so leftovers can be told apart from whatever
/// else is in the cache directory.
const TEMP_DIR_PREFIX: &str = ".versi-update-";

/// Download and apply a packaged Versi update, working in a temporary directory under
/// `cache_dir`.
///
/// # Errors
/// Returns an error when downloading, verifying, extracting, or applying the update fails.
pub async fn download_and_apply(
    client: &reqwest::Client,
    download: &UpdateDownload,
    cache_dir: &Path,
    progress: mpsc::Sender<UpdateProgress>,
) -> Result<(), AutoUpdateError> {
    std::fs::create_dir_all(cache_dir)
        .map_err(|error| AutoUpdateError::io("failed to create cache directory", error))?;

    let temp_dir = tempfile::Builder::new()
        .prefix(TEMP_DIR_PREFIX)
        .tempdir_in(cache_dir)
        .map_err(|error| AutoUpdateError::io("failed to create temp directory", error))?;

    let url = download.url.as_str();
    if !url.starts_with("https://github.com/") {
        return Err(AutoUpdateError::Invalid(format!(
            "Refusing to download update from untrusted domain: {url}"
        )));
    }

    let download_path = temp_dir.path().join("update.zip");

    info!("Downloading update from {url}");
    download::download_file(client, url, &download_path, &progress).await?;
    extract::verify_download_checksum(&download.sha256, &download_path)?;

    let _ = progress.send(UpdateProgress::Extracting).await;
    let extract_dir = temp_dir.path().join("extracted");
    std::fs::create_dir_all(&extract_dir)
        .map_err(|error| AutoUpdateError::io("failed to create extraction directory", error))?;
    extract::extract_zip(&download_path, &extract_dir)?;

    let _ = progress.send(UpdateProgress::Applying).await;
    apply::apply_update(&extract_dir)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{RESTARTED_ARG, apply};

    #[test]
    fn a_restart_tells_the_new_process_that_it_is_a_successor() {
        let command = apply::restart_command(Path::new("/Applications/Versi.app"));
        let args: Vec<_> = command.get_args().collect();

        if cfg!(target_os = "macos") {
            // `open` keeps for itself whatever comes before `--args`.
            assert_eq!(
                args,
                ["-n", "/Applications/Versi.app", "--args", RESTARTED_ARG]
            );
        } else {
            assert_eq!(args, [RESTARTED_ARG]);
        }
    }
}
