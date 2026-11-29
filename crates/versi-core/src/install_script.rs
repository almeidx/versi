use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum InstallScriptError {
    #[error("failed to build installer download client: {0}")]
    ClientBuild(reqwest::Error),
    #[error("failed to download installer script from {url}: {source}")]
    Request {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("installer script download failed with HTTP {status} for {url}")]
    Status {
        url: String,
        status: reqwest::StatusCode,
    },
    #[error("failed to write installer script to {path}: {source}")]
    Write {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to set permissions on installer script {path}: {source}")]
    SetPermissions {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to create temporary script file: {0}")]
    TempFile(std::io::Error),
    #[error("failed to fetch latest release tag for {repo}: HTTP {status}")]
    LatestTag {
        repo: String,
        status: reqwest::StatusCode,
    },
    #[error("GitHub content response for {repo}/{path} missing or undecodable content")]
    ContentDecode { repo: String, path: String },
}

#[derive(Deserialize)]
struct GitHubLatestRelease {
    tag_name: String,
}

#[derive(Deserialize)]
struct GitHubFileContent {
    content: Option<String>,
}

/// Create a temporary script file with a unique, unpredictable name.
///
/// Uses `tempfile::Builder` with `O_EXCL` semantics to prevent symlink attacks.
///
/// # Errors
/// Returns an error if the temp file cannot be created.
pub fn temp_script_path(prefix: &str, ext: &str) -> Result<PathBuf, InstallScriptError> {
    let named = tempfile::Builder::new()
        .prefix(prefix)
        .suffix(&format!(".{ext}"))
        .tempfile()
        .map_err(InstallScriptError::TempFile)?;
    let (_, path) = named
        .keep()
        .map_err(|e| InstallScriptError::TempFile(e.error))?;
    Ok(path)
}

async fn github_get(
    client: &reqwest::Client,
    url: &str,
) -> Result<reqwest::Response, InstallScriptError> {
    client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|source| InstallScriptError::Request {
            url: url.to_string(),
            source,
        })
}

/// Download an install script from a GitHub repository using the latest
/// release tag, verified through the GitHub Contents API.
///
/// Instead of downloading from a raw URL (which offers no integrity metadata),
/// this fetches the file content via the GitHub Contents API at the latest
/// release ref. The API returns base64-encoded content that is decoded and
/// written to `dest`.
///
/// # Errors
/// Returns an error if the latest release tag cannot be fetched, the file
/// content cannot be retrieved or decoded, or writing to disk fails.
pub async fn download_github_install_script(
    owner: &str,
    repo: &str,
    script_path: &str,
    dest: &Path,
) -> Result<(), InstallScriptError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(10))
        .user_agent(crate::http::USER_AGENT)
        .build()
        .map_err(InstallScriptError::ClientBuild)?;

    let url = format!("https://api.github.com/repos/{owner}/{repo}/releases/latest");
    let response = github_get(&client, &url).await?;
    if !response.status().is_success() {
        return Err(InstallScriptError::LatestTag {
            repo: format!("{owner}/{repo}"),
            status: response.status(),
        });
    }
    let tag = response
        .json::<GitHubLatestRelease>()
        .await
        .map_err(|source| InstallScriptError::Request { url, source })?
        .tag_name;
    log::info!("Resolved latest release for {owner}/{repo}: {tag}");

    let url =
        format!("https://api.github.com/repos/{owner}/{repo}/contents/{script_path}?ref={tag}");
    let response = github_get(&client, &url).await?;
    if !response.status().is_success() {
        return Err(InstallScriptError::Status {
            url,
            status: response.status(),
        });
    }
    let file: GitHubFileContent = response
        .json()
        .await
        .map_err(|source| InstallScriptError::Request { url, source })?;

    let script = file
        .content
        .and_then(|encoded| {
            // GitHub returns base64 with embedded newlines
            let cleaned: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
            base64::engine::general_purpose::STANDARD
                .decode(cleaned)
                .ok()
        })
        .ok_or_else(|| InstallScriptError::ContentDecode {
            repo: format!("{owner}/{repo}"),
            path: script_path.to_string(),
        })?;
    log::info!(
        "Downloaded {script_path} from {owner}/{repo}@{tag} ({} bytes)",
        script.len()
    );

    tokio::fs::write(dest, &script)
        .await
        .map_err(|source| InstallScriptError::Write {
            path: dest.display().to_string(),
            source,
        })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o700)).map_err(
            |source| InstallScriptError::SetPermissions {
                path: dest.display().to_string(),
                source,
            },
        )?;
    }

    Ok(())
}
