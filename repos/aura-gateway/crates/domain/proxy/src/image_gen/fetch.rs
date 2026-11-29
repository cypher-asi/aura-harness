//! Reference-image fetching with SSRF protection.

use base64::Engine;

/// Check if an IP address is private/internal (loopback, private, link-local).
fn is_private_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback()          // 127.0.0.0/8
            || v4.is_private()        // 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16
            || v4.is_link_local()     // 169.254.0.0/16 (cloud metadata)
            || v4.is_unspecified()    // 0.0.0.0
            || v4.is_broadcast() // 255.255.255.255
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()          // ::1
            || v6.is_unspecified()    // ::
            // IPv4-mapped IPv6 (::ffff:x.x.x.x)
            || v6.to_ipv4_mapped().map_or(false, |v4| {
                v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
            })
        }
    }
}

/// Validate that a URL is safe to fetch (no SSRF).
fn validate_fetch_url(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("Invalid URL: {e}"))?;

    match parsed.scheme() {
        "http" | "https" => {}
        scheme => return Err(format!("Unsupported URL scheme: {scheme}")),
    }

    let host = parsed.host_str().ok_or("URL has no host")?;

    // Try parsing as IP address first (handles decimal, hex, octal, IPv6 forms)
    // reqwest::Url normalises IPs during parsing, so host_str() for an IP URL
    // will be the canonical form (e.g. "127.0.0.1" for decimal 2130706433).
    // Also try stripping brackets for IPv6.
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        if is_private_ip(ip) {
            return Err("URL points to a private/internal address".into());
        }
    }

    // Block known internal hostnames
    if host == "localhost"
        || host == "metadata.google.internal"
        || host.ends_with(".internal")
        || host.ends_with(".local")
    {
        return Err("URL points to a private/internal address".into());
    }

    Ok(())
}

/// Build a reqwest client that does not follow redirects (SSRF protection).
fn no_redirect_client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default()
}

/// Fetch an image URL as raw bytes.
pub(super) async fn fetch_image_bytes(
    _client: &reqwest::Client,
    url: &str,
) -> Result<Vec<u8>, String> {
    if url.starts_with("data:") {
        // Base64 data URL
        let b64 = url.find(',').map(|i| &url[i + 1..]).unwrap_or(url);
        return base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| format!("Invalid base64: {e}"));
    }

    validate_fetch_url(url)?;

    let resp = no_redirect_client()
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("Failed to fetch image: {e}"))?;

    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("Failed to read image: {e}"))
}

/// Fetch an image URL as base64 data + MIME type.
pub(super) async fn fetch_image_as_base64(
    _client: &reqwest::Client,
    url: &str,
) -> Result<(String, String), String> {
    if url.starts_with("data:") {
        // Extract MIME and base64 from data URL
        let mime = url
            .strip_prefix("data:")
            .and_then(|s| s.split(';').next())
            .unwrap_or("image/png")
            .to_string();
        let b64 = url.find(',').map(|i| &url[i + 1..]).unwrap_or(url);
        return Ok((b64.to_string(), mime));
    }

    validate_fetch_url(url)?;

    let resp = no_redirect_client()
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("Failed to fetch image: {e}"))?;

    let mime = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/png")
        .to_string();

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read image: {e}"))?;

    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok((b64, mime))
}
