use base64::Engine;
use serde::Deserialize;
use tokio::process::Command;

use crate::error::BackendError;

#[derive(Deserialize)]
struct LatestRelease {
    tag_name: String,
}

#[derive(Deserialize)]
struct FileContent {
    content: Option<String>,
}

async fn github_json<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
) -> Result<T, reqwest::Error> {
    client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

/// Fetch `script_path` as of the latest release of a GitHub repository.
///
/// The Contents API is used instead of a raw URL so the script comes from a
/// tagged release rather than whatever the default branch holds.
async fn download_script(
    client: &reqwest::Client,
    repo: &str,
    script_path: &str,
) -> Result<Vec<u8>, BackendError> {
    let failed =
        |details: String| BackendError::install_failed("download installer script", details);

    let release: LatestRelease = github_json(
        client,
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
    )
    .await
    .map_err(|error| failed(format!("could not find the latest {repo} release: {error}")))?;
    let tag = release.tag_name;

    let file: FileContent = github_json(
        client,
        &format!("https://api.github.com/repos/{repo}/contents/{script_path}?ref={tag}"),
    )
    .await
    .map_err(|error| failed(format!("could not fetch {script_path} at {tag}: {error}")))?;

    let script = file
        .content
        .and_then(|encoded| {
            // GitHub returns base64 with embedded newlines
            let cleaned: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
            base64::engine::general_purpose::STANDARD
                .decode(cleaned)
                .ok()
        })
        .ok_or_else(|| failed(format!("{repo} returned no content for {script_path}")))?;

    log::info!(
        "Downloaded {script_path} from {repo}@{tag} ({} bytes)",
        script.len()
    );
    Ok(script)
}

/// Download `script_path` from the latest release of the GitHub repository `repo`
/// (`owner/name`) and run it with bash.
///
/// # Errors
///
/// Returns [`BackendError::InstallFailed`] when downloading or executing the
/// script fails.
pub async fn run_github_install_script(
    client: &reqwest::Client,
    repo: &str,
    script_path: &str,
) -> Result<(), BackendError> {
    let script = download_script(client, repo, script_path).await?;

    let file = tempfile::Builder::new()
        .prefix("versi-install-")
        .suffix(".sh")
        .tempfile()
        .map_err(|error| BackendError::install_failed("create temp script", error.to_string()))?;
    tokio::fs::write(file.path(), &script)
        .await
        .map_err(|error| BackendError::install_failed("write temp script", error.to_string()))?;

    let status = Command::new("bash").arg(file.path()).status().await?;
    if status.success() {
        Ok(())
    } else {
        Err(BackendError::install_failed(
            "run installer script",
            format!("{repo}/{script_path} failed"),
        ))
    }
}
