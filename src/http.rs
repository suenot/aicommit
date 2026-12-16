//! Shared HTTP client for every provider: proxy and request timeout.
//!
//! reqwest already honors HTTP_PROXY, HTTPS_PROXY, ALL_PROXY and NO_PROXY.
//! An explicit proxy (--proxy, AICOMMIT_PROXY or network.proxy in the config)
//! replaces them for every request; NO_PROXY still applies to it.

use std::sync::OnceLock;
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetSettings {
    pub proxy: Option<String>,
    pub timeout_secs: Option<u64>,
}

static NET: OnceLock<NetSettings> = OnceLock::new();

/// Stores the resolved network settings; called once at startup.
pub fn init(settings: NetSettings) {
    let _ = NET.set(settings);
}

fn settings() -> NetSettings {
    NET.get().cloned().unwrap_or_default()
}

/// Request timeout in seconds: the configured one, or the caller's default.
pub fn timeout_secs(default_secs: u64) -> u64 {
    settings().timeout_secs.filter(|s| *s > 0).unwrap_or(default_secs)
}

/// The explicit proxy (--proxy, AICOMMIT_PROXY or network.proxy), if one is set.
pub fn proxy() -> Option<String> {
    settings().proxy.map(|p| p.trim().to_string()).filter(|p| !p.is_empty())
}

/// The timeout the user set, without a default.
pub fn explicit_timeout() -> Option<u64> {
    settings().timeout_secs.filter(|s| *s > 0)
}

/// A client with the configured proxy and timeout.
pub fn client(default_timeout_secs: u64) -> Result<reqwest::Client, String> {
    build(&settings(), default_timeout_secs)
}

fn build(s: &NetSettings, default_timeout_secs: u64) -> Result<reqwest::Client, String> {
    let timeout = s.timeout_secs.filter(|t| *t > 0).unwrap_or(default_timeout_secs);
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(timeout));
    if let Some(url) = s.proxy.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        let proxy = reqwest::Proxy::all(url)
            .map_err(|e| format!("Invalid proxy URL: {}", e))?
            .no_proxy(reqwest::NoProxy::from_env());
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_with_and_without_proxy() {
        assert!(build(&NetSettings::default(), 30).is_ok());
        let with_proxy = NetSettings { proxy: Some("http://127.0.0.1:3128".into()), timeout_secs: Some(5) };
        assert!(build(&with_proxy, 30).is_ok());
        let socks = NetSettings { proxy: Some("socks5://127.0.0.1:1080".into()), timeout_secs: None };
        assert!(build(&socks, 30).is_ok());
        let bad = NetSettings { proxy: Some("::not a url::".into()), timeout_secs: None };
        assert!(build(&bad, 30).is_err());
    }
}
