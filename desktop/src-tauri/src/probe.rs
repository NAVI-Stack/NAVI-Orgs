//! Reachability check: `GET <origin>/api/health` (design B2.9).

use std::net::IpAddr;
use std::time::Duration;

use reqwest::redirect::Policy;
use url::{Host, Url};

use crate::logger;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_REDIRECTS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    Reachable,
    /// The reason is for the log only; it is never shown to the user.
    Unreachable(String),
}

impl Probe {
    pub fn is_reachable(&self) -> bool {
        matches!(self, Probe::Reachable)
    }
}

/// Reachable iff the status is 2xx and the body is a JSON object with a string `status`.
pub fn classify(status: u16, body: &str) -> Probe {
    if !(200..300).contains(&status) {
        return Probe::Unreachable(format!("status {status}"));
    }
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(value) if value.get("status").is_some_and(|s| s.is_string()) => Probe::Reachable,
        Ok(_) => Probe::Unreachable("health body has no string status".to_string()),
        Err(_) => Probe::Unreachable("health body is not JSON".to_string()),
    }
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => false,
    }
}

/// Checks that `origin` serves a Paperclip health response.
pub async fn check(origin: &str) -> Probe {
    let result = run(origin).await;
    if let Probe::Unreachable(reason) = &result {
        logger::info(format!("check of {} failed: {reason}", logger::origin_of(origin)));
    }
    result
}

async fn run(origin: &str) -> Probe {
    let base = match Url::parse(origin) {
        Ok(url) => url,
        Err(_) => return Probe::Unreachable("invalid origin".to_string()),
    };
    let target = match base.join("/api/health") {
        Ok(url) => url,
        Err(_) => return Probe::Unreachable("invalid health url".to_string()),
    };
    let mut builder = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .redirect(Policy::limited(MAX_REDIRECTS));
    if is_loopback(&base) {
        builder = builder.no_proxy();
    }
    let client = match builder.build() {
        Ok(client) => client,
        Err(err) => return Probe::Unreachable(format!("client error: {err}")),
    };
    let response = match client.get(target).send().await {
        Ok(response) => response,
        Err(err) => return Probe::Unreachable(format!("request failed: {err}")),
    };
    let status = response.status().as_u16();
    match response.text().await {
        Ok(body) => classify(status, &body),
        Err(err) => Probe::Unreachable(format!("body failed: {err}")),
    }
}
