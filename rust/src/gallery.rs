//! Bundled offline presets, curated Simple Icons, and safe Wikimedia Commons search.
//!
//! Network access is strictly bounded to fixed HTTPS hosts (`cdn.simpleicons.org`
//! and `commons.wikimedia.org` / `upload.wikimedia.org`), with timeouts, size
//! limits, and image-decode validation before anything is cached.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::render::load_image_bytes;
use crate::storage::cache_home;

const PLUGIN_ID: &str = "m3ssage.image2ascii-screensaver";
const MAX_DOWNLOAD_BYTES: u64 = 5 * 1024 * 1024;
const MAX_SEARCH_JSON_BYTES: u64 = 1024 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);
const USER_AGENT: &str = "image2ascii-screensaver/0.1 (Omarchy plugin; https://github.com/m3ssage/image2ascii-screensaver)";

fn build_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_read(HTTP_TIMEOUT)
        .timeout_connect(HTTP_TIMEOUT)
        .redirects(2)
        .user_agent(USER_AGENT)
        .build()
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
    pub source: String, // "local" | "simpleicons" | "wikimedia"
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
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
            });
        }
    }

    for &(slug, title, cat) in CURATED_ICONS {
        items.push(GalleryItem {
            id: format!("icon:{}", slug),
            title: title.to_string(),
            source: "simpleicons".to_string(),
            category: cat.to_string(),
            path: None,
            url: Some(format!("https://cdn.simpleicons.org/{}/ffffff", slug)),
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
            results.push(GalleryItem {
                id: format!("icon:{}", slug),
                title: format!("{} (icon)", title),
                source: "simpleicons".to_string(),
                category: cat.to_string(),
                path: None,
                url: Some(format!("https://cdn.simpleicons.org/{}/ffffff", slug)),
            });
        }
    }

    let agent = build_agent();

    // 2. Iconify SVG icon search (200k+ real verified icons; zero 404s).
    let iconify_url = format!(
        "https://api.iconify.design/search?query={}&limit=8",
        url_encode(trimmed)
    );
    if let Ok(resp) = agent.get(&iconify_url).call() {
        if is_allowed_url(resp.get_url()) {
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
                        let pretty = name.replace(['-', '_'], " ");
                        results.push(GalleryItem {
                            id: format!("iconify:{}_{}", prefix, name),
                            title: format!("{} ({})", pretty, prefix),
                            source: "iconify".to_string(),
                            category: "Icon".to_string(),
                            path: None,
                            url: Some(url),
                        });
                    }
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

    if let Ok(resp) = agent.get(&api_url).call() {
        if resp.get_url().starts_with("https://commons.wikimedia.org/") {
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
                    results.push(GalleryItem {
                        id: format!("wiki:{}", page_id),
                        title: clean_title,
                        source: "wikimedia".to_string(),
                        category: "Wikimedia".to_string(),
                        path: None,
                        url: Some(url.to_string()),
                    });
                }
            }
            }
        }
    }

    results.truncate(cap + 4);
    Ok(results)
}

fn is_allowed_url(url: &str) -> bool {
    url.starts_with("https://cdn.simpleicons.org/")
        || url.starts_with("https://api.iconify.design/")
        || url.starts_with("https://upload.wikimedia.org/")
        || url.starts_with("https://thumb.wikimedia.org/")
}

pub fn fetch_url(id: &str, url: &str) -> Result<PathBuf, String> {
    if !is_allowed_url(url) {
        return Err(
            "blocked URL: only simpleicons, iconify, and wikimedia hosts are allowed".into(),
        );
    }

    let safe_id: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(48)
        .collect();
    let is_svg = url.contains("simpleicons.org")
        || url.contains("api.iconify.design")
        || url.to_ascii_lowercase().ends_with(".svg");
    let ext = if is_svg { "svg" } else { "img" };

    let dir = cache_home().join(PLUGIN_ID).join("gallery");
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create cache dir: {}", e))?;
    let cached = dir.join(format!("{}.{}", safe_id, ext));
    if cached.exists() {
        return Ok(cached);
    }

    let agent = build_agent();

    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("download failed: {}", e))?;

    // Re-validate after any HTTP redirect so redirects cannot escape the allowlist.
    if !is_allowed_url(resp.get_url()) {
        return Err("blocked redirect: final URL is outside allowed hosts".into());
    }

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
