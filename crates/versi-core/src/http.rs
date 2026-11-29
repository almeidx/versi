pub const USER_AGENT: &str = concat!("Versi/", env!("CARGO_PKG_VERSION"));

/// Consumes a failed response and returns the start of its body as
/// `": <body>"` for error messages, or an empty string when there is none.
pub(crate) async fn error_body_snippet(response: reqwest::Response) -> String {
    match response.text().await {
        Ok(body) if !body.is_empty() => {
            let end = body.char_indices().nth(160).map_or(body.len(), |(i, _)| i);
            format!(": {}", &body[..end])
        }
        _ => String::new(),
    }
}
