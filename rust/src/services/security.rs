use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderValue};
use reqwest::{Method, StatusCode};
use tokio::time::Instant;
use url::Url;

/// Check whether an IPv4 address is private, reserved or otherwise special-use.
pub fn is_forbidden_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_documentation()
        || ip.is_multicast()
        // 0.0.0.0/8 "this network"
        || a == 0
        // 100.64.0.0/10 CGNAT
        || (a == 100 && (b & 0b1100_0000) == 64)
        // 192.0.0.0/24 IETF protocol assignments
        || (a == 192 && b == 0 && c == 0)
        // 192.88.99.0/24 6to4 relay (deprecated)
        || (a == 192 && b == 88 && c == 99)
        // 198.18.0.0/15 benchmarking
        || (a == 198 && (b & 0b1111_1110) == 18)
        // 240.0.0.0/4 reserved, including broadcast
        || a >= 240
}

/// Check whether an IPv6 address is non-public. Only global unicast (2000::/3)
/// is accepted, plus forms embedding a public IPv4 address.
pub fn is_forbidden_ipv6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let embedded = |hi: u16, lo: u16| {
        let [a, b] = hi.to_be_bytes();
        let [c, d] = lo.to_be_bytes();
        is_forbidden_ipv4(Ipv4Addr::new(a, b, c, d))
    };

    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_forbidden_ipv4(v4);
    }
    // NAT64 well-known prefix 64:ff9b::/96
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return embedded(s[6], s[7]);
    }
    // Loopback, unspecified, IPv4-compatible, local NAT64, discard, unique local,
    // link/site local and multicast all live outside global unicast.
    if (s[0] & 0xe000) != 0x2000 {
        return true;
    }
    // 6to4 2002::/16
    if s[0] == 0x2002 {
        return embedded(s[1], s[2]);
    }
    // 2001::/23 IETF assignments (Teredo, benchmarking), 2001:db8::/32 and
    // 3fff::/20 documentation
    (s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8)) || (s[0] == 0x3fff && s[1] < 0x1000)
}

pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        IpAddr::V6(v6) => is_forbidden_ipv6(v6),
    }
}

const FORBIDDEN_IPV4_MSG: &str = "Akses ditolak: IP internal/lokal tidak diizinkan.";
const FORBIDDEN_IPV6_MSG: &str = "Akses ditolak: IPv6 internal/lokal tidak diizinkan.";
const FORBIDDEN_DNS_MSG: &str = "Akses ditolak: domain mengarah ke alamat IP internal/terlarang.";

/// Scheme and hostname rules. IP addresses are checked separately by the policy.
fn check_url_shape(url: &Url) -> Result<(), FetchError> {
    let blocked = |msg| Err(FetchError::Blocked(msg));
    if url.scheme() != "http" && url.scheme() != "https" {
        return blocked("Validasi gagal: hanya protokol http dan https yang diizinkan.");
    }
    match url.host() {
        None => blocked("Validasi gagal: host URL tidak ditemukan."),
        Some(url::Host::Domain(domain)) => {
            let lower = domain.trim_end_matches('.').to_ascii_lowercase();
            if lower.is_empty()
                || lower == "localhost"
                || lower.ends_with(".localhost")
                || lower.ends_with(".local")
                || lower.ends_with(".internal")
            {
                return blocked("Akses ditolak: hostname internal/lokal tidak diizinkan.");
            }
            Ok(())
        }
        Some(_) => Ok(()),
    }
}

/// Synchronous syntax + literal-IP + reserved-hostname check for public HTTP(S) URLs.
/// This does not resolve DNS: use [`SafeFetcher`] to actually connect.
pub fn validate_public_http_url_syntax(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Validasi gagal: url tidak boleh kosong.".to_string());
    }
    let parsed = Url::parse(trimmed)
        .map_err(|_| "Validasi gagal: url harus berupa URL yang valid.".to_string())?;
    check_url_shape(&parsed).map_err(|e| e.to_string())?;
    match parsed.host() {
        Some(url::Host::Ipv4(v4)) if is_forbidden_ipv4(v4) => Err(FORBIDDEN_IPV4_MSG.to_string()),
        Some(url::Host::Ipv6(v6)) if is_forbidden_ipv6(v6) => Err(FORBIDDEN_IPV6_MSG.to_string()),
        _ => Ok(parsed),
    }
}

/// Full SSRF-safe validation: syntax + literal IP + DNS resolution check.
pub async fn validate_public_http_url(raw: &str) -> Result<Url, String> {
    let parsed = validate_public_http_url_syntax(raw)?;
    SafeFetcher::public()
        .resolve_checked(&parsed)
        .await
        .map_err(|e| e.to_string())?;
    Ok(parsed)
}

/// Errors are shown to users, so they never carry resolved addresses.
#[derive(Debug)]
pub enum FetchError {
    InvalidUrl,
    Blocked(&'static str),
    Dns,
    Timeout,
    TooManyRedirects(usize),
    TooLarge(usize),
    Network,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl => f.write_str("Validasi gagal: url harus berupa URL yang valid."),
            Self::Blocked(msg) => f.write_str(msg),
            Self::Dns => f.write_str("Gagal me-resolve DNS untuk host tujuan."),
            Self::Timeout => f.write_str("Waktu permintaan habis."),
            Self::TooManyRedirects(max) => write!(f, "Terlalu banyak redirect (batas {max})."),
            Self::TooLarge(max) => {
                write!(f, "Respons melebihi batas ukuran maksimal ({max} bytes).")
            }
            Self::Network => f.write_str("Gagal terhubung ke server tujuan."),
        }
    }
}

impl FetchError {
    /// True when the destination itself was refused, so no fallback may use it.
    pub fn is_rejected_destination(&self) -> bool {
        matches!(self, Self::InvalidUrl | Self::Blocked(_) | Self::Dns)
    }
}

#[async_trait]
pub trait HostResolver: Send + Sync {
    async fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>>;
}

struct SystemResolver;

#[async_trait]
impl HostResolver for SystemResolver {
    async fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>> {
        let addrs = tokio::net::lookup_host((host, port)).await?;
        Ok(addrs.map(|a| a.ip()).collect())
    }
}

/// Fails every lookup, so a pinned client can never reach an unvalidated name.
struct NoDns;

impl reqwest::dns::Resolve for NoDns {
    fn resolve(&self, _name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async { Err("DNS di luar alamat yang sudah divalidasi".into()) })
    }
}

/// One request to a user-controlled URL.
pub struct FetchRequest {
    pub method: Method,
    pub url: String,
    pub headers: HeaderMap,
    pub body: Option<Vec<u8>>,
    /// Deadline for the whole operation: DNS, redirects and body.
    pub timeout: Duration,
    /// 0 returns the redirect response itself.
    pub max_redirects: usize,
    /// 0 skips reading the body.
    pub max_body: usize,
}

impl FetchRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::GET,
            url: url.into(),
            headers: HeaderMap::new(),
            body: None,
            timeout: Duration::from_secs(10),
            max_redirects: 10,
            max_body: 0,
        }
    }

    pub fn header(mut self, name: &'static str, value: &'static str) -> Self {
        self.headers.insert(name, HeaderValue::from_static(value));
        self
    }
}

#[derive(Debug)]
pub struct SafeResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub final_url: Url,
    /// Kept separate so callers still see the status when reading the body fails.
    pub body: Result<Vec<u8>, FetchError>,
}

impl SafeResponse {
    pub fn into_text(self) -> Result<String, FetchError> {
        self.body.map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

/// Headers that may follow a redirect to another origin.
const CROSS_ORIGIN_HEADERS: [&str; 3] = ["accept", "accept-language", "user-agent"];
const DNS_TIMEOUT: Duration = Duration::from_secs(3);

/// SSRF-safe HTTP client: every hop is resolved, checked and pinned.
#[derive(Clone)]
pub struct SafeFetcher {
    resolver: Arc<dyn HostResolver>,
    /// Always empty in production. See [`SafeFetcher::for_local_tests`].
    test_loopback: Vec<SocketAddr>,
}

impl SafeFetcher {
    /// The production policy: system DNS, public addresses only.
    pub fn public() -> Self {
        Self {
            resolver: Arc::new(SystemResolver),
            test_loopback: Vec::new(),
        }
    }

    /// Test seam: a fake resolver plus exact loopback sockets that may be reached.
    /// It cannot open any non-loopback address, and tools never construct it.
    #[doc(hidden)]
    pub fn for_local_tests(resolver: Arc<dyn HostResolver>, loopback: &[SocketAddr]) -> Self {
        assert!(
            loopback.iter().all(|a| a.ip().is_loopback()),
            "only loopback sockets can be allowed"
        );
        Self {
            resolver,
            test_loopback: loopback.to_vec(),
        }
    }

    /// True only for the test seam above, so mocks can speak plain HTTP.
    pub(crate) fn allows_plain_http(&self) -> bool {
        !self.test_loopback.is_empty()
    }

    /// Resolve the URL host and reject it if any answer is forbidden.
    pub(crate) async fn resolve_checked(&self, url: &Url) -> Result<Vec<SocketAddr>, FetchError> {
        check_url_shape(url)?;
        let port = url.port_or_known_default().ok_or(FetchError::InvalidUrl)?;
        let (ips, message) = match url.host() {
            Some(url::Host::Ipv4(ip)) => (vec![IpAddr::V4(ip)], FORBIDDEN_IPV4_MSG),
            Some(url::Host::Ipv6(ip)) => (vec![IpAddr::V6(ip)], FORBIDDEN_IPV6_MSG),
            Some(url::Host::Domain(domain)) => {
                let lookup = self.resolver.resolve(domain, port);
                let ips = tokio::time::timeout(DNS_TIMEOUT, lookup)
                    .await
                    .map_err(|_| FetchError::Dns)?
                    .map_err(|_| FetchError::Dns)?;
                (ips, FORBIDDEN_DNS_MSG)
            }
            None => return Err(FetchError::InvalidUrl),
        };
        if ips.is_empty() {
            return Err(FetchError::Dns);
        }
        let addrs: Vec<SocketAddr> = ips
            .into_iter()
            .map(|ip| SocketAddr::new(ip, port))
            .collect();
        if addrs
            .iter()
            .any(|a| is_forbidden_ip(a.ip()) && !self.test_loopback.contains(a))
        {
            return Err(FetchError::Blocked(message));
        }
        Ok(addrs)
    }

    /// Send the request, following and revalidating redirects by hand.
    pub async fn fetch(&self, request: FetchRequest) -> Result<SafeResponse, FetchError> {
        let deadline = Instant::now() + request.timeout;
        let max_body = request.max_body;
        let (mut response, final_url) = tokio::time::timeout_at(deadline, self.follow(request))
            .await
            .map_err(|_| FetchError::Timeout)??;
        let status = response.status();
        let headers = response.headers().clone();
        let body = if max_body == 0 {
            Ok(Vec::new())
        } else {
            tokio::time::timeout_at(deadline, read_bytes_limited(&mut response, max_body))
                .await
                .unwrap_or(Err(FetchError::Timeout))
        };
        Ok(SafeResponse {
            status,
            headers,
            final_url,
            body,
        })
    }

    async fn follow(&self, request: FetchRequest) -> Result<(reqwest::Response, Url), FetchError> {
        let mut url = Url::parse(request.url.trim()).map_err(|_| FetchError::InvalidUrl)?;
        let mut headers = request.headers;
        let mut hops = 0;

        loop {
            let addrs = self.resolve_checked(&url).await?;
            let response = pinned_client(&url, &addrs)?
                .request(request.method.clone(), url.clone())
                .headers(headers.clone());
            let response = match &request.body {
                Some(body) => response.body(body.clone()),
                None => response,
            };
            let response = response.send().await.map_err(|e| {
                if e.is_timeout() {
                    FetchError::Timeout
                } else {
                    FetchError::Network
                }
            })?;

            let is_redirect = matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308);
            if request.max_redirects == 0 || !is_redirect {
                return Ok((response, url));
            }
            let Some(next) = redirect_target(&url, response.headers()) else {
                return Ok((response, url));
            };
            if hops >= request.max_redirects {
                return Err(FetchError::TooManyRedirects(request.max_redirects));
            }
            hops += 1;
            if next.origin() != url.origin() {
                headers = headers
                    .iter()
                    .filter(|(name, _)| CROSS_ORIGIN_HEADERS.contains(&name.as_str()))
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect();
            }
            url = next;
        }
    }
}

/// The absolute URL named by the Location header, if any.
pub fn redirect_target(base: &Url, headers: &HeaderMap) -> Option<Url> {
    let location = headers.get(reqwest::header::LOCATION)?.to_str().ok()?;
    base.join(location).ok()
}

/// A client that can only connect to `addrs` for the host of `url`.
fn pinned_client(url: &Url, addrs: &[SocketAddr]) -> Result<reqwest::Client, FetchError> {
    let mut builder = reqwest::Client::builder()
        .user_agent("PersonalMcpHub/1.0")
        // A proxy would resolve the name itself and bypass the pinning.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(NoDns));
    if let Some(url::Host::Domain(domain)) = url.host() {
        builder = builder.resolve_to_addrs(domain, addrs);
    }
    builder.build().map_err(|_| FetchError::Network)
}

async fn read_bytes_limited(
    res: &mut reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    if res
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return Err(FetchError::TooLarge(max_bytes));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| FetchError::Network)? {
        if buf.len() + chunk.len() > max_bytes {
            return Err(FetchError::TooLarge(max_bytes));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Read a response body up to `max_bytes` to prevent OOM on large/malicious payloads.
pub async fn read_text_limited(
    mut res: reqwest::Response,
    max_bytes: usize,
) -> Result<String, String> {
    let buf = read_bytes_limited(&mut res, max_bytes)
        .await
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_ssrf_schemes_and_internal_hosts() {
        let blocked = [
            "file:///etc/passwd",
            "ftp://example.com/a",
            "http://127.0.0.1:8080/admin",
            "http://localhost:3000",
            "http://sub.localhost/test",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.5/secret",
            "http://172.16.0.1/",
            "http://192.168.1.1/",
            "http://100.64.0.1/",
            "http://0.0.0.0/",
            "http://[::1]:8080/",
            "http://[::ffff:127.0.0.1]/",
            "http://redis.internal:6379",
            "http://printer.local/",
        ];
        for url in blocked {
            assert!(
                validate_public_http_url_syntax(url).is_err(),
                "Expected SSRF block for {url}"
            );
        }
    }

    #[test]
    fn allows_public_https_and_http_urls() {
        assert!(validate_public_http_url_syntax("https://nour.web.id").is_ok());
        assert!(validate_public_http_url_syntax("https://1.1.1.1/dns-query").is_ok());
        assert!(validate_public_http_url_syntax("http://example.com/feed.xml").is_ok());
    }
}
