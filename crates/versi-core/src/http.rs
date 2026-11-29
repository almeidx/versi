use serde::de::DeserializeOwned;
use thiserror::Error;

/// What clients passed to this crate have to send as their user agent; GitHub rejects
/// requests without one.
pub const USER_AGENT: &str = concat!("Versi/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Error)]
pub enum FetchError {
    #[error("request failed: {0}")]
    Request(#[source] reqwest::Error),
    #[error("HTTP {status}{body_snippet}")]
    HttpStatus {
        status: reqwest::StatusCode,
        /// `": <start of the body>"`, or empty when there was none.
        body_snippet: String,
    },
    #[error("unexpected response: {0}")]
    Parse(#[source] reqwest::Error),
}

pub(crate) async fn get_json<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
) -> Result<T, FetchError> {
    let response = client.get(url).send().await.map_err(FetchError::Request)?;

    let status = response.status();
    if !status.is_success() {
        let body_snippet = match response.text().await {
            Ok(body) if !body.is_empty() => {
                let end = body.char_indices().nth(160).map_or(body.len(), |(i, _)| i);
                format!(": {}", &body[..end])
            }
            _ => String::new(),
        };
        return Err(FetchError::HttpStatus {
            status,
            body_snippet,
        });
    }

    response.json().await.map_err(FetchError::Parse)
}
