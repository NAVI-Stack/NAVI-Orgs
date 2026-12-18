//! Validation and normalization of user-typed server addresses (design B2.8).

use std::fmt;

use url::Url;

/// Longest accepted input, in characters, after trimming.
pub const MAX_INPUT_LEN: usize = 2048;

/// Every failure collapses to this one error; the UI shows a single message for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidUrl;

impl fmt::Display for InvalidUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid server address")
    }
}

impl std::error::Error for InvalidUrl {}

/// Turns typed input into a normalized http(s) origin such as `https://paperclip.example.com`.
///
/// Trims, prepends `https://` when there is no `://`, requires http or https and a host,
/// rejects userinfo, and drops path, query and fragment. Duplicates are detected by comparing
/// the returned origins.
pub fn normalize(input: &str) -> Result<String, InvalidUrl> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_INPUT_LEN {
        return Err(InvalidUrl);
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let url = Url::parse(&candidate).map_err(|_| InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(InvalidUrl);
    }
    if url.host_str().map_or(true, str::is_empty) {
        return Err(InvalidUrl);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(InvalidUrl);
    }
    Ok(url.origin().ascii_serialization())
}

/// `host[:port]` of an origin, as the shell page shows it. Falls back to the input.
pub fn host_of(origin: &str) -> String {
    match Url::parse(origin) {
        Ok(url) => match (url.host_str(), url.port()) {
            (Some(host), Some(port)) => format!("{host}:{port}"),
            (Some(host), None) => host.to_string(),
            _ => origin.to_string(),
        },
        Err(_) => origin.to_string(),
    }
}
