mod apply;
mod download;
mod extract;

use std::path::Path;

use log::info;
use thiserror::Error;
use tokio::sync::mpsc;

pub use apply::{cleanup_old_app_bundle, restart_app};

#[derive(Debug, Clone)]
pub enum UpdateProgress {
    Downloading { downloaded: u64, total: u64 },
    Extracting,
    Applying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyResult {
    RestartRequired,
    ExitForInstaller,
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
    #[error("{context}: {details}")]
    Platform {
        context: &'static str,
        details: String,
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

fn sanitize_asset_name(download_url: &str) -> &str {
    let raw_name = download_url.rsplit('/').next().unwrap_or("update-download");
    Path::new(raw_name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && !n.contains(".."))
        .unwrap_or("update-download")
}

/// Download and apply a packaged Versi update.
///
/// # Errors
/// Returns an error when downloading, extracting, or applying the update fails.
pub async fn download_and_apply(
    client: &reqwest::Client,
    download_url: &str,
    expected_sha256: Option<&str>,
    progress: mpsc::Sender<UpdateProgress>,
) -> Result<ApplyResult, AutoUpdateError> {
    let cache_dir = versi_platform::AppPaths::new()
        .map_err(|error| AutoUpdateError::Platform {
            context: "failed to resolve app paths",
            details: error.to_string(),
        })?
        .cache_dir;
    std::fs::create_dir_all(&cache_dir)
        .map_err(|error| AutoUpdateError::io("failed to create cache directory", error))?;

    let temp_dir = tempfile::tempdir_in(&cache_dir)
        .map_err(|error| AutoUpdateError::io("failed to create temp directory", error))?;

    if !download_url.starts_with("https://github.com/") {
        return Err(AutoUpdateError::Invalid(format!(
            "Refusing to download update from untrusted domain: {download_url}"
        )));
    }

    let file_name = sanitize_asset_name(download_url);
    let download_path = temp_dir.path().join(file_name);

    info!("Downloading update from {download_url}");
    download::download_file(client, download_url, &download_path, &progress).await?;
    extract::verify_download_checksum(expected_sha256, file_name, &download_path)?;

    let is_msi = Path::new(file_name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("msi"));
    if is_msi {
        let _ = progress.send(UpdateProgress::Applying).await;
        let _ = temp_dir.keep();
        return apply::apply_msi(&download_path);
    }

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
    use super::sanitize_asset_name;

    #[test]
    fn sanitize_asset_name_extracts_filename_from_url() {
        assert_eq!(
            sanitize_asset_name("https://github.com/releases/download/v1.0/versi-macos.zip"),
            "versi-macos.zip"
        );
    }

    #[test]
    fn sanitize_asset_name_falls_back_for_unusable_names() {
        assert_eq!(
            sanitize_asset_name("https://example.com/"),
            "update-download"
        );
        assert_eq!(
            sanitize_asset_name("https://evil.com/.."),
            "update-download"
        );
    }
}
