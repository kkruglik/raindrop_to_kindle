use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use dom_smoothie::{ParsePolicy, Readability};
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    header::{ACCEPT, ACCEPT_LANGUAGE, HeaderMap, HeaderValue},
};

use crate::errors::ScraperError;

const MAX_SCRAPE_REDIRECTS: usize = 10;
const MIN_TEXT_LEN: usize = 500;

/// Returns true only for globally routable addresses. Rejects loopback, private
/// (RFC 1918), CGNAT, link-local (incl. cloud metadata 169.254.169.254),
/// unspecified, broadcast, multicast, documentation, reserved, IPv6 ULA,
/// IPv6 link-local and NAT64 ranges. IPv4-mapped IPv6 is checked as IPv4.
fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (o[1] & 0xC0) == 64)
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
                || o[0] >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] == 0x2001 && s[1] == 0x0db8)
                || (s[0] == 0x0064 && s[1] == 0xff9b))
        }
    }
}

/// DNS resolver that fails if any resolved address is non-public, so a
/// hostname pointing at internal infrastructure can never be connected to.
/// reqwest connects to exactly the addresses returned here, so the validated
/// IP is the one used (no DNS-rebinding window).
struct PublicOnlyResolver;

impl Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if addrs.is_empty() {
                return Err(format!("host '{host}' did not resolve to any address").into());
            }
            if let Some(blocked) = addrs.iter().find(|a| !is_public_ip(a.ip())) {
                tracing::warn!(
                    host = %host,
                    blocked_ip = %blocked.ip(),
                    "blocked scrape of host resolving to non-public address"
                );
                return Err(format!(
                    "host '{host}' resolves to non-public address {}",
                    blocked.ip()
                )
                .into());
            }
            let addrs: Addrs = Box::new(addrs.into_iter());
            Ok(addrs)
        })
    }
}

/// Checks scheme and, for IP-literal hosts (which bypass DNS resolution),
/// that the address is public. Hostnames are checked by `PublicOnlyResolver`.
fn validate_scrape_url(url: &reqwest::Url) -> Result<(), ScraperError> {
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(ScraperError::InvalidUrlScheme(other.to_owned())),
    }
    let host = url.host_str().ok_or(ScraperError::NoHost)?;
    let bare_host = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare_host.parse::<IpAddr>() {
        if !is_public_ip(ip) {
            return Err(ScraperError::NonPublicIpAddress(ip));
        }
    }
    Ok(())
}

pub async fn scrape_url(client: &reqwest::Client, url: &str) -> Result<String, ScraperError> {
    let parsed = reqwest::Url::parse(url).map_err(ScraperError::UrlParse)?;
    validate_scrape_url(&parsed)?;
    let resp = client
        .get(parsed)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(ScraperError::Request)?;

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    let is_html = content_type
        .as_deref()
        .is_some_and(|v| v.starts_with("text/html") || v.starts_with("application/xhtml"));

    if !is_html {
        return Err(ScraperError::NotHtml { content_type });
    }

    let html = resp.text().await.map_err(ScraperError::Request)?;
    extract_article_html(&html)
}

/// Returns the cleaned article HTML. Plain text loses the difference between code and prose,
/// HTML keeps `<pre>`, headings and lists, so code blocks stay readable on Kindle.
fn extract_article_html(html: &str) -> Result<String, ScraperError> {
    // Moderate, not the default Strict: Strict drops elements whose class looks "unlikely"
    // (e.g. `highlight--with-header` contains "header"), which removed every code block on realpython.
    let article = Readability::new(html, None, None)
        .map_err(ScraperError::Extraction)?
        .parse_with_policy(ParsePolicy::Moderate)
        .map_err(ScraperError::Extraction)?;
    // The length check uses the plain text: HTML tags must not count as article text.
    let len = article.text_content.trim().chars().count();
    if len < MIN_TEXT_LEN {
        return Err(ScraperError::ContentTooShort {
            len,
            min: MIN_TEXT_LEN,
        });
    }
    Ok(article.content.to_string())
}

fn base_client_builder() -> reqwest::ClientBuilder {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml;q=0.9,*/*;q=0.8"),
    );
    headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));

    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36")
        .default_headers(headers)
}

pub fn build_http_client() -> reqwest::Result<reqwest::Client> {
    base_client_builder().build()
}

/// Client for fetching arbitrary user-supplied URLs. Hardened against SSRF:
/// hostnames resolving to non-public IPs are refused, every redirect hop is
/// re-validated, and proxies are disabled so resolution happens locally.
pub fn build_scraper_client() -> reqwest::Result<reqwest::Client> {
    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_SCRAPE_REDIRECTS {
            return attempt.error(format!("too many redirects (> {MAX_SCRAPE_REDIRECTS})"));
        }
        match validate_scrape_url(attempt.url()) {
            Ok(()) => attempt.follow(),
            Err(reason) => {
                tracing::warn!(
                    redirect_to = %attempt.url(),
                    reason = %reason,
                    "blocked unsafe redirect while scraping"
                );
                attempt.error(reason)
            }
        }
    });

    base_client_builder()
        .no_proxy()
        .dns_resolver(PublicOnlyResolver)
        .redirect(redirect_policy)
        .build()
}
