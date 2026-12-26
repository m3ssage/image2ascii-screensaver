//! Bundled offline presets, curated Simple Icons, Iconify, and Wikimedia Commons search.
//!
//! Network access is strictly bounded to fixed HTTPS hosts (`cdn.simpleicons.org`,
//! `api.iconify.design`, `commons.wikimedia.org`, `upload.wikimedia.org`, and
//! `thumb.wikimedia.org`), with automatic redirects disabled, per-hop redirect
//! destination validation before following, timeouts, per-request and batch
//! transfer caps, and image-decode validation before anything is cached.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::DynamicImage;
use serde::{Deserialize, Serialize};

use crate::render::load_image_bytes;
use crate::storage::cache_home;

const PLUGIN_ID: &str = "m3ssage.image2ascii-screensaver";
const MAX_DOWNLOAD_BYTES: u64 = 5 * 1024 * 1024;
const MAX_THUMB_BYTES: u64 = 1024 * 1024;
const MAX_THUMB_BATCH_BYTES: u64 = 6 * 1024 * 1024;
const MAX_THUMB_BATCH: usize = 20;
const THUMB_MAX_DIM: u32 = 64;
const MAX_SEARCH_JSON_BYTES: u64 = 1024 * 1024;
const MAX_REDIRECTS: usize = 2;
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);
const THUMB_TIMEOUT: Duration = Duration::from_secs(5);
const USER_AGENT: &str = "image2ascii-screensaver/1.0 (Omarchy plugin; https://github.com/m3ssage/image2ascii-screensaver)";

const ALLOWED_MEDIA_HOSTS: &[&str] = &[
    "cdn.simpleicons.org",
    "api.iconify.design",
    "upload.wikimedia.org",
    "thumb.wikimedia.org",
];

fn build_agent_with_timeout(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_read(timeout)
        .timeout_connect(timeout)
        // Automatic redirects are disabled; every redirect hop is validated
        // against the host allowlist by `get_allowed` before any request is sent.
        .redirects(0)
        .user_agent(USER_AGENT)
        .build()
}

fn build_agent() -> ureq::Agent {
    build_agent_with_timeout(HTTP_TIMEOUT)
}

fn https_origin(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let (authority, _) = rest.split_once('/')?;
    if authority.is_empty() {
        return None;
    }
    Some(&url[.."https://".len() + authority.len()])
}

fn resolve_redirect_target(
    current_url: &str,
    location: &str,
    allowed_hosts: &[&str],
) -> Option<String> {
    let loc = location.trim();
    if loc.is_empty() || loc.contains('\r') || loc.contains('\n') {
        return None;
    }
    let next = if loc.starts_with("https://") {
        loc.to_string()
    } else if loc.starts_with('/') && !loc.starts_with("//") {
        let origin = https_origin(current_url)?;
        format!("{}{}", origin, loc)
    } else {
        return None;
    };
    if has_allowed_https_host(&next, allowed_hosts) {
        Some(next)
    } else {
        None
    }
}

/// Perform an HTTPS GET with automatic redirects disabled, validating both the
/// initial URL and every redirect `Location` destination *before* sending any
/// request to that host.
fn get_allowed(
    agent: &ureq::Agent,
    url: &str,
    allowed_hosts: &[&str],
) -> Result<(String, ureq::Response), String> {
    let mut current = url.to_string();
    for hop in 0..=MAX_REDIRECTS {
        if !has_allowed_https_host(&current, allowed_hosts) {
            return Err("blocked URL: destination is outside allowed hosts".into());
        }
        let resp = agent
            .get(&current)
            .call()
            .map_err(|e| format!("download failed: {}", e))?;
        let status = resp.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECTS {
                return Err("too many redirects".into());
            }
            let loc = resp
                .header("location")
                .ok_or_else(|| "redirect missing Location header".to_string())?;
            current = resolve_redirect_target(&current, loc, allowed_hosts)
                .ok_or_else(|| "blocked redirect: destination is outside allowed hosts".to_string())?;
            continue;
        }
        if (200..300).contains(&status) {
            return Ok((current, resp));
        }
        return Err(format!("unexpected HTTP status {}", status));
    }
    Err("too many redirects".into())
}

fn read_bounded_json(resp: ureq::Response) -> Option<serde_json::Value> {
    let mut buf = Vec::new();
    resp.into_reader()
        .take(MAX_SEARCH_JSON_BYTES + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > MAX_SEARCH_JSON_BYTES {
        return None;
    }
    serde_json::from_slice(&buf).ok()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GalleryItem {
    pub id: String,
    pub title: String,
    pub source: String, // "local" | "simpleicons" | "iconify" | "wikimedia"
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ThumbRequest {
    pub id: String,
    pub url: String,
}

fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(48)
        .collect()
}

fn thumbs_dir() -> PathBuf {
    cache_home().join(PLUGIN_ID).join("thumbs")
}

fn cached_thumb_path(id: &str) -> Option<String> {
    let safe_id = sanitize_id(id);
    if safe_id.is_empty() {
        return None;
    }
    let path = thumbs_dir().join(format!("{}.png", safe_id));
    if path.is_file() {
        Some(path.to_string_lossy().into_owned())
    } else {
        None
    }
}

const CURATED_ICONS: &[(&str, &str, &str)] = &[
    ("archlinux", "Arch Linux", "OS"),
    ("linux", "Linux Tux", "OS"),
    ("nixos", "NixOS", "OS"),
    ("rust", "Rust", "Dev"),
    ("neovim", "Neovim", "Dev"),
    ("gnubash", "Bash", "Dev"),
    ("git", "Git", "Dev"),
    ("github", "GitHub", "Dev"),
    ("docker", "Docker", "Dev"),
    ("python", "Python", "Dev"),
    ("hyprland", "Hyprland", "Desktop"),
    ("wayland", "Wayland", "Desktop"),
    ("firefox", "Firefox", "Apps"),
    ("steam", "Steam", "Apps"),
    ("spotify", "Spotify", "Apps"),
    ("ghostty", "Ghostty", "Apps"),
];

pub fn list_presets(presets_dir: &Path) -> Vec<GalleryItem> {
    let mut items = Vec::new();

    if let Ok(entries) = fs::read_dir(presets_dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        for path in files {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "svg" | "png" | "jpg" | "jpeg" | "webp") {
                continue;
            }
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("preset");
            let title = stem
                .split(['-', '_'])
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        None => String::new(),
                        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            items.push(GalleryItem {
                id: format!("local:{}", stem),
                title,
                source: "local".to_string(),
                category: "Built-in".to_string(),
                path: Some(path.to_string_lossy().into_owned()),
                url: None,
                thumb_path: None,
            });
        }
    }

    for &(slug, title, cat) in CURATED_ICONS {
        let id = format!("icon:{}", slug);
        let thumb_path = cached_thumb_path(&id);
        items.push(GalleryItem {
            id,
            title: title.to_string(),
            source: "simpleicons".to_string(),
            category: cat.to_string(),
            path: None,
            url: Some(format!("https://cdn.simpleicons.org/{}/ffffff", slug)),
            thumb_path,
        });
    }

    items
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{:02X}", other)),
        }
    }
    out
}

pub fn search_online(query: &str, limit: usize) -> Result<Vec<GalleryItem>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let cap = limit.clamp(1, 20);
    let mut results = Vec::new();

    // 1. Matching curated Simple Icons (known to exist).
    let q_lower = trimmed.to_ascii_lowercase();
    for &(slug, title, cat) in CURATED_ICONS {
        if slug.contains(&q_lower) || title.to_ascii_lowercase().contains(&q_lower) {
            let id = format!("icon:{}", slug);
            let thumb_path = cached_thumb_path(&id);
            results.push(GalleryItem {
                id,
                title: format!("{} (icon)", title),
                source: "simpleicons".to_string(),
                category: cat.to_string(),
                path: None,
                url: Some(format!("https://cdn.simpleicons.org/{}/ffffff", slug)),
                thumb_path,
            });
        }
    }

    let agent = build_agent();

    // 2. Iconify SVG icon search (200k+ real verified icons; zero 404s).
    let iconify_url = format!(
        "https://api.iconify.design/search?query={}&limit=8",
        url_encode(trimmed)
    );
    if let Ok((_final_url, resp)) = get_allowed(&agent, &iconify_url, &["api.iconify.design"]) {
        if let Some(val) = read_bounded_json(resp) {
            if let Some(icons) = val.get("icons").and_then(|v| v.as_array()) {
                for icon_val in icons.iter().take(8) {
                    let Some(full) = icon_val.as_str() else { continue };
                    let Some((prefix, name)) = full.split_once(':') else { continue };
                    if prefix.is_empty()
                        || name.is_empty()
                        || !prefix.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                    {
                        continue;
                    }
                    let url = format!(
                        "https://api.iconify.design/{}/{}.svg?color=%23ffffff&height=512",
                        prefix, name
                    );
                    let id = format!("iconify:{}_{}", prefix, name);
                    let thumb_path = cached_thumb_path(&id);
                    let pretty = name.replace(['-', '_'], " ");
                    results.push(GalleryItem {
                        id,
                        title: format!("{} ({})", pretty, prefix),
                        source: "iconify".to_string(),
                        category: "Icon".to_string(),
                        path: None,
                        url: Some(url),
                        thumb_path,
                    });
                }
            }
        }
    }

    // 3. Wikimedia Commons image search.
    let api_url = format!(
        "https://commons.wikimedia.org/w/api.php?action=query&format=json&generator=search&gsrnamespace=6&gsrlimit={}&gsrsearch={}&prop=imageinfo&iiprop=url%7Cmime&iiurlwidth=640",
        cap,
        url_encode(trimmed)
    );

    if let Ok((_final_url, resp)) = get_allowed(&agent, &api_url, &["commons.wikimedia.org"]) {
        if let Some(val) = read_bounded_json(resp) {
            if let Some(pages) = val
                .get("query")
                .and_then(|q| q.get("pages"))
                .and_then(|p| p.as_object())
            {
                for (page_id, page) in pages {
                    let title_raw = page
                        .get("title")
                        .and_then(|t| t.as_str())
                        .unwrap_or("Image");
                    let info = page
                        .get("imageinfo")
                        .and_then(|a| a.as_array())
                        .and_then(|a| a.first());
                    let Some(info) = info else { continue };
                    let mime = info.get("mime").and_then(|m| m.as_str()).unwrap_or("");
                    if !matches!(
                        mime,
                        "image/png" | "image/jpeg" | "image/webp" | "image/svg+xml" | "image/gif"
                    ) {
                        continue;
                    }
                    // Prefer thumburl (already 640px PNG/JPG, even for huge SVGs/photos).
                    let url = info
                        .get("thumburl")
                        .and_then(|u| u.as_str())
                        .or_else(|| info.get("url").and_then(|u| u.as_str()));
                    let Some(url) = url else { continue };
                    if !is_allowed_url(url) {
                        continue;
                    }
                    let clean_title = title_raw
                        .strip_prefix("File:")
                        .unwrap_or(title_raw)
                        .chars()
                        .take(48)
                        .collect::<String>();
                    let id = format!("wiki:{}", page_id);
                    let thumb_path = cached_thumb_path(&id);
                    results.push(GalleryItem {
                        id,
                        title: clean_title,
                        source: "wikimedia".to_string(),
                        category: "Wikimedia".to_string(),
                        path: None,
                        url: Some(url.to_string()),
                        thumb_path,
                    });
                }
            }
        }
    }

    results.truncate(cap + 4);
    Ok(results)
}

fn has_allowed_https_host(url: &str, allowed_hosts: &[&str]) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some((authority, _path)) = rest.split_once('/') else {
        return false;
    };
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains(':')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains('\\')
    {
        return false;
    }
    allowed_hosts
        .iter()
        .any(|host| authority.eq_ignore_ascii_case(host))
}

pub fn is_allowed_url(url: &str) -> bool {
    has_allowed_https_host(url, ALLOWED_MEDIA_HOSTS)
}

fn is_svg_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let without_query = lower.split(['?', '#']).next().unwrap_or(&lower);
    has_allowed_https_host(url, &["cdn.simpleicons.org", "api.iconify.design"])
        || without_query.ends_with(".svg")
}

/// Fetch, validate, downscale, and cache gallery thumbnails on behalf of QML so
/// Qt never loads remote search-provided URLs directly.
pub fn fetch_thumbs(items: &[ThumbRequest]) -> BTreeMap<String, String> {
    let mut resolved = BTreeMap::new();
    let dir = thumbs_dir();
    if fs::create_dir_all(&dir).is_err() {
        return resolved;
    }

    let agent = build_agent_with_timeout(THUMB_TIMEOUT);
    let mut total_downloaded: u64 = 0;

    for item in items.iter().take(MAX_THUMB_BATCH) {
        let safe_id = sanitize_id(&item.id);
        if safe_id.is_empty() {
            continue;
        }
        let cached = dir.join(format!("{}.png", safe_id));
        if cached.is_file() {
            resolved.insert(item.id.clone(), cached.to_string_lossy().into_owned());
            continue;
        }
        if !is_allowed_url(&item.url) {
            continue;
        }
        let remaining = MAX_THUMB_BATCH_BYTES.saturating_sub(total_downloaded);
        if remaining == 0 {
            break;
        }
        let per_item_cap = MAX_THUMB_BYTES.min(remaining);

        let Ok((final_url, resp)) = get_allowed(&agent, &item.url, ALLOWED_MEDIA_HOSTS) else {
            continue;
        };

        let mut bytes = Vec::new();
        if resp
            .into_reader()
            .take(per_item_cap + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            continue;
        }
        total_downloaded = total_downloaded.saturating_add(bytes.len() as u64);
        if bytes.is_empty() || bytes.len() as u64 > per_item_cap {
            continue;
        }

        let is_svg = is_svg_url(&final_url) || is_svg_url(&item.url);
        let Ok(img) = load_image_bytes(&bytes, if is_svg { Some("svg") } else { None }) else {
            continue;
        };

        let thumb = DynamicImage::ImageRgba8(img).thumbnail(THUMB_MAX_DIM, THUMB_MAX_DIM);
        let tmp = dir.join(format!(".{}.{}.tmp", safe_id, std::process::id()));
        if thumb
            .save_with_format(&tmp, image::ImageFormat::Png)
            .is_err()
        {
            let _ = fs::remove_file(&tmp);
            continue;
        }
        if fs::rename(&tmp, &cached).is_err() {
            let _ = fs::remove_file(&tmp);
            continue;
        }
        resolved.insert(item.id.clone(), cached.to_string_lossy().into_owned());
    }

    resolved
}

pub fn fetch_url(id: &str, url: &str) -> Result<PathBuf, String> {
    if !is_allowed_url(url) {
        return Err(
            "blocked URL: only simpleicons, iconify, and wikimedia hosts are allowed".into(),
        );
    }

    let safe_id = sanitize_id(id);
    let is_svg = is_svg_url(url);
    let ext = if is_svg { "svg" } else { "img" };

    let dir = cache_home().join(PLUGIN_ID).join("gallery");
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create cache dir: {}", e))?;
    let cached = dir.join(format!("{}.{}", safe_id, ext));
    if cached.exists() {
        return Ok(cached);
    }

    let agent = build_agent();
    let (_final_url, resp) = get_allowed(&agent, url, ALLOWED_MEDIA_HOSTS)?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(MAX_DOWNLOAD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("failed reading response: {}", e))?;

    if bytes.len() as u64 > MAX_DOWNLOAD_BYTES {
        return Err("image exceeds 5 MB download limit".into());
    }
    if bytes.is_empty() {
        return Err("empty response from server".into());
    }

    // Validate the downloaded bytes actually decode as an image/SVG before saving.
    load_image_bytes(&bytes, if is_svg { Some("svg") } else { None })?;

    let tmp = cached.with_extension("tmp");
    fs::write(&tmp, &bytes).map_err(|e| format!("cannot write cache file: {}", e))?;
    fs::rename(&tmp, &cached).map_err(|e| format!("cannot finalize cache file: {}", e))?;

    Ok(cached)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_url_enforces_exact_https_host() {
        assert!(is_allowed_url("https://cdn.simpleicons.org/rust/ffffff"));
        assert!(is_allowed_url(
            "https://api.iconify.design/mdi/home.svg?color=%23ffffff"
        ));
        assert!(is_allowed_url(
            "https://upload.wikimedia.org/wikipedia/commons/a/ab/Test.png"
        ));
        assert!(is_allowed_url("https://thumb.wikimedia.org/img.png"));

        // Scheme, host spoofing, userinfo, port, and arbitrary domains must be rejected.
        assert!(!is_allowed_url("http://cdn.simpleicons.org/rust/ffffff"));
        assert!(!is_allowed_url("file:///etc/passwd"));
        assert!(!is_allowed_url("https://evil.example/image.png"));
        assert!(!is_allowed_url(
            "https://cdn.simpleicons.org.evil.example/rust"
        ));
        assert!(!is_allowed_url(
            "https://cdn.simpleicons.org@evil.example/rust"
        ));
        assert!(!is_allowed_url(
            "https://cdn.simpleicons.org:8443/rust/ffffff"
        ));
        assert!(!is_allowed_url("https://cdn.simpleicons.org"));
        assert!(!is_allowed_url(
            "https://evil.example/https://cdn.simpleicons.org/rust"
        ));
    }

    #[test]
    fn fetch_thumbs_rejects_disallowed_urls_without_network() {
        let reqs = vec![
            ThumbRequest {
                id: "bad:http".into(),
                url: "http://127.0.0.1:9/test.png".into(),
            },
            ThumbRequest {
                id: "bad:host".into(),
                url: "https://example.invalid/tracker.png".into(),
            },
            ThumbRequest {
                id: "bad:file".into(),
                url: "file:///etc/hostname".into(),
            },
        ];
        let out = fetch_thumbs(&reqs);
        assert!(out.is_empty());
    }

    #[test]
    fn redirect_targets_are_validated_before_following() {
        let base = "https://cdn.simpleicons.org/rust/ffffff";
        assert_eq!(
            resolve_redirect_target(base, "/rust/ffffff?v=2", ALLOWED_MEDIA_HOSTS).as_deref(),
            Some("https://cdn.simpleicons.org/rust/ffffff?v=2")
        );
        assert_eq!(
            resolve_redirect_target(
                base,
                "https://upload.wikimedia.org/wikipedia/commons/a/ab/Test.png",
                ALLOWED_MEDIA_HOSTS
            )
            .as_deref(),
            Some("https://upload.wikimedia.org/wikipedia/commons/a/ab/Test.png")
        );

        // External host, protocol-relative, HTTP downgrade, and non-root relative must be rejected.
        assert_eq!(
            resolve_redirect_target(base, "https://evil.example/payload.png", ALLOWED_MEDIA_HOSTS),
            None
        );
        assert_eq!(
            resolve_redirect_target(base, "//evil.example/payload.png", ALLOWED_MEDIA_HOSTS),
            None
        );
        assert_eq!(
            resolve_redirect_target(base, "http://cdn.simpleicons.org/rust/ffffff", ALLOWED_MEDIA_HOSTS),
            None
        );
        assert_eq!(
            resolve_redirect_target(base, "relative/path.svg", ALLOWED_MEDIA_HOSTS),
            None
        );
    }
}
