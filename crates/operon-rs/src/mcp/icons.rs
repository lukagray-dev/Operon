//! Read connector artwork as bounded image data for Settings.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer};
use url::{Host, Url};

pub(super) const MAX_ICON_BYTES: usize = 128 * 1024;

/// Keep only HTTPS image URLs or image data. The Settings UI renders the
/// result in an image element without inserting publisher markup into the DOM.
pub(super) fn declared_icon(src: &str) -> Option<String> {
    if let Some(data) = src.strip_prefix("data:image/") {
        let (_, encoded) = data.split_once(";base64,")?;
        if encoded.len() > MAX_ICON_BYTES.div_ceil(3) * 4 {
            return None;
        }
        return image_data(&STANDARD.decode(encoded).ok()?);
    }
    Some(public_url(src)?.into())
}

/// Portable plugin manifests can name either a presentation logo or the
/// smaller composer icon. Both refer to the plugin's own artwork.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn plugin_icon(manifest: &serde_json::Value) -> Option<&str> {
    manifest["interface"]["logo"]
        .as_str()
        .or_else(|| manifest["interface"]["composerIcon"].as_str())
        .or_else(|| manifest["icon"].as_str())
}

pub(super) fn registry_icon<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let Some(entries) = value.as_array() else {
        return Ok(None);
    };
    // The settings surface is dark. Prefer an icon intended for it, then any
    // neutral artwork. Preserve the publisher's ordering within each group.
    for theme in [Some("dark"), None, Some("light")] {
        if let Some(icon) = entries
            .iter()
            .filter(|entry| entry["theme"].as_str() == theme)
            .filter_map(|entry| entry["src"].as_str().and_then(declared_icon))
            .next()
        {
            return Ok(Some(icon));
        }
    }
    Ok(None)
}

pub(super) fn image_data(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_ICON_BYTES {
        return None;
    }
    let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "jpeg"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "webp"
    } else if bytes.starts_with(b"GIF89a") || bytes.starts_with(b"GIF87a") {
        "gif"
    } else {
        let xml = std::str::from_utf8(bytes).ok()?;
        if !xml.contains("<svg") || xml.contains("<!DOCTYPE") {
            return None;
        }
        "svg+xml"
    };
    Some(format!(
        "data:image/{format};base64,{}",
        STANDARD.encode(bytes)
    ))
}

fn public_url(raw: &str) -> Option<Url> {
    if raw.len() > 4096 {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let Host::Domain(host) = url.host()? else {
        return None;
    };
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && host.contains('.')
        && !host.ends_with('.')
        && !host.ends_with(".localhost")
        && !host.ends_with(".local"))
    .then_some(url)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn is_public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            a != 0
                && a < 224
                && !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !(a == 100 && (64..=127).contains(&b))
                && !matches!(
                    (a, b, c),
                    (192, 0, 0 | 2)
                        | (192, 88, 99)
                        | (198, 18 | 19, _)
                        | (198, 51, 100)
                        | (203, 0, 113)
                )
        }
        std::net::IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..0x4000).contains(&a)
                && !(a == 0x2001 && (b < 0x200 || b == 0x0db8))
                && !matches!(a, 0x2002 | 0x3fff)
        }
    }
}

/// Fetch the original artwork without expanding the frontend's image CSP.
/// Pin each HTTPS connection to its checked DNS results, including redirects.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub async fn fetch(raw: &str) -> Option<String> {
    tokio::time::timeout(std::time::Duration::from_secs(8), fetch_image(raw))
        .await
        .ok()
        .flatten()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
async fn fetch_image(raw: &str) -> Option<String> {
    use reqwest::{header::LOCATION, redirect::Policy};

    let mut url = public_url(raw)?;
    for _ in 0..4 {
        let host = url.host_str()?;
        let addrs: Vec<_> = tokio::net::lookup_host((host, 443)).await.ok()?.collect();
        if addrs.is_empty() || addrs.iter().any(|addr| !is_public_ip(addr.ip())) {
            return None;
        }
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .resolve_to_addrs(host, &addrs)
            .build()
            .ok()?;
        let mut response = client.get(url.clone()).send().await.ok()?;
        if response.status().is_redirection() {
            let next = url
                .join(response.headers().get(LOCATION)?.to_str().ok()?)
                .ok()?;
            url = public_url(next.as_str())?;
            continue;
        }
        if !response.status().is_success()
            || response
                .content_length()
                .is_some_and(|size| size > MAX_ICON_BYTES as u64)
        {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if chunk.len() > MAX_ICON_BYTES - bytes.len() {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        return image_data(&bytes);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_dark_original_artwork_and_rejects_unsafe_sources() {
        let input = serde_json::json!([
            {"src":"https://example.com/neutral.png"},
            {"theme":"dark","src":"file:///private/icon.png"},
            {"theme":"dark","src":"https://example.com/dark.svg"}
        ]);
        assert_eq!(
            registry_icon(input).unwrap().as_deref(),
            Some("https://example.com/dark.svg")
        );
        for url in [
            "http://example.com/logo.svg",
            "https://127.0.0.1/logo.svg",
            "https://[::ffff:127.0.0.1]/logo.svg",
            "https://user@example.com/logo.svg",
            "https://test.localhost/logo.svg",
            "https://example.com:8443/logo.svg",
        ] {
            assert!(declared_icon(url).is_none(), "{url}");
        }
        assert!(image_data(b"<html>error</html>").is_none());
        assert!(image_data(&vec![0; MAX_ICON_BYTES + 1]).is_none());
        let original = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path fill=\"#2266ff\"/></svg>";
        let data = image_data(original).unwrap();
        assert_eq!(declared_icon(&data).as_deref(), Some(data.as_str()));
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[tokio::test]
    async fn blocks_local_icon_requests_before_connecting() {
        for ip in [
            "10.1.1.1",
            "127.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fe80::1",
            "fc00::1",
            "2002:7f00:1::1",
        ] {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_public_ip("1.1.1.1".parse().unwrap()));
        assert!(fetch("https://127.0.0.1/logo.svg").await.is_none());
    }
}
