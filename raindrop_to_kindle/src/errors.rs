use thiserror::Error;

#[derive(Error, Debug)]
pub(crate) enum ScraperError {
    /// The url string is not a valid url at all.
    #[error("failed to parse url")]
    UrlParse(#[source] url::ParseError),

    /// Only http/https are allowed.
    #[error("unsupported url scheme '{0}'")]
    InvalidUrlScheme(String),

    #[error("url has no host")]
    NoHost,

    /// SSRF guard for IP-literal hosts. Hostnames resolving to private IPs and blocked
    /// redirects are rejected inside reqwest, so they arrive as `Request` instead.
    #[error("refusing to fetch non-public address {0}")]
    NonPublicIpAddress(std::net::IpAddr),

    /// Everything reqwest reports: network, timeout, non-2xx status (error_for_status),
    /// blocked DNS/redirect, body read. Inspect the inner error for retry decisions.
    #[error("failed to fetch page")]
    Request(#[source] reqwest::Error),

    #[error("not an HTML page (content-type: {content_type:?})")]
    NotHtml { content_type: Option<String> },

    /// dom_smoothie failed to build or parse the document.
    #[error("failed to extract article")]
    Extraction(#[source] dom_smoothie::ReadabilityError),

    #[error("too little text: {len} chars, need at least {min} (JS-rendered page or paywall?)")]
    ContentTooShort { len: usize, min: usize },
}

#[derive(Error, Debug)]
pub(crate) enum RaindropError {
    /// Network-level failure: DNS, TLS, connection refused, timeout. Usually worth retrying.
    #[error("request to raindrop api failed")]
    Request(#[source] reqwest::Error),

    /// 401: the user's token is invalid or revoked. Retrying won't help; the user must fix it.
    #[error("raindrop token is invalid or expired")]
    Unauthorized,

    /// 404: the collection id is wrong or not accessible with this token.
    #[error("raindrop collection {0:?} not found")]
    CollectionNotFound(crate::raindrop::RaindropCollectionId),

    /// Any other non-200 status. Kept as StatusCode so the caller can still inspect it (e.g. 5xx -> retry).
    #[error("raindrop api returned unexpected status {0}")]
    UnexpectedStatus(reqwest::StatusCode),

    /// 200 OK, but the body doesn't match our structs: an API change or a bug on our side.
    #[error("failed to decode raindrop api response")]
    Decode(#[source] reqwest::Error),
}
