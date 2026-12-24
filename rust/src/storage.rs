//! Atomic writes to ~/.config/omarchy/branding/screensaver.txt, staging for
//! live preview, and deduplicated timestamped backup history.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Local;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const PLUGIN_ID: &str = "m3ssage.image2ascii-screensaver";
const MAX_BACKUPS: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    pub id: String,
    pub label: String,
    pub created_at: String,
    pub sha256: String,
    pub cols: usize,
    pub rows: usize,
    pub is_original: bool,
    pub filename: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct BackupIndex {
    entries: Vec<BackupEntry>,
}

pub fn config_home() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg);
        }
    }
    home_dir().join(".config")
}

pub fn state_home() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg);
        }
    }
    home_dir().join(".local").join("state")
}

pub fn cache_home() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg);
        }
    }
    home_dir().join(".cache")
}

pub fn runtime_dir() -> PathBuf {
    if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") {
        if !rt.is_empty() {
            return PathBuf::from(rt).join(PLUGIN_ID);
        }
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
    let safe_user: String = user
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(32)
        .collect();
    std::env::temp_dir().join(format!("{}-{}", PLUGIN_ID, safe_user))
}

fn safe_backup_path(filename: &str) -> Result<PathBuf, String> {
    if filename.is_empty()
        || filename == "."
        || filename == ".."
        || filename.contains('/')
        || filename.contains('\\')
        || Path::new(filename).file_name() != Some(OsStr::new(filename))
    {
        return Err(format!("invalid backup filename: {}", filename));
    }
    Ok(backups_dir().join(filename))
}

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

pub fn screensaver_path() -> PathBuf {
    config_home()
        .join("omarchy")
        .join("branding")
        .join("screensaver.txt")
}

pub fn backups_dir() -> PathBuf {
    state_home().join(PLUGIN_ID).join("backups")
}

fn index_path() -> PathBuf {
    backups_dir().join("index.json")
}

fn sha256_hex(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn measure_art(art: &str) -> (usize, usize) {
    let lines: Vec<&str> = art.lines().collect();
    let rows = lines.len();
    let cols = lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    (cols, rows)
}

fn sanitize_slug(input: &str) -> String {
    let mut out = String::new();
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == '-' || ch == '_' || ch == ' ') && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "screensaver".to_string()
    } else {
        trimmed
    }
}

fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), nanos));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("cannot create {}: {}", tmp.display(), e))?;
    if let Err(e) = file.write_all(content.as_bytes()).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot write {}: {}", tmp.display(), e));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("cannot replace {}: {}", path.display(), e)
    })?;
    Ok(())
}

fn load_index() -> BackupIndex {
    let path = index_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return BackupIndex::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_index(index: &BackupIndex) -> Result<(), String> {
    let json = serde_json::to_string_pretty(index)
        .map_err(|e| format!("cannot serialize backup index: {}", e))?;
    atomic_write(&index_path(), &json)
}

/// Record arbitrary art content in the backup history (deduplicated by SHA-256).
fn record_snapshot(content: &str, label: &str, mark_original_if_first: bool) -> Result<Option<BackupEntry>, String> {
    if content.trim().is_empty() {
        return Ok(None);
    }

    let hash = sha256_hex(content);
    let mut index = load_index();
    if let Some(existing) = index.entries.iter().find(|e| e.sha256 == hash) {
        return Ok(Some(existing.clone()));
    }

    let is_original = mark_original_if_first && !index.entries.iter().any(|e| e.is_original);
    let now = Local::now();
    let stamp = now.format("%Y%m%d-%H%M%S").to_string();
    let slug = if is_original {
        "original".to_string()
    } else {
        sanitize_slug(label)
    };
    let id = format!("{}-{}", stamp, &hash[..8]);
    let filename = format!("{}_{}.txt", id, slug);
    let dest = backups_dir().join(&filename);
    atomic_write(&dest, content)?;

    let (cols, rows) = measure_art(content);
    let entry = BackupEntry {
        id,
        label: if is_original {
            "Original screensaver".to_string()
        } else {
            label.to_string()
        },
        created_at: now.format("%Y-%m-%d %H:%M").to_string(),
        sha256: hash,
        cols,
        rows,
        is_original,
        filename,
    };

    index.entries.insert(0, entry.clone());

    // Trim oldest non-original backups beyond MAX_BACKUPS.
    while index.entries.len() > MAX_BACKUPS {
        if let Some(pos) = index.entries.iter().rposition(|e| !e.is_original) {
            let removed = index.entries.remove(pos);
            if let Ok(path) = safe_backup_path(&removed.filename) {
                let _ = fs::remove_file(path);
            }
        } else {
            break;
        }
    }

    save_index(&index)?;
    Ok(Some(entry))
}

/// Snapshot the current screensaver.txt (if it exists and isn't already backed up).
pub fn backup_current(label: &str) -> Result<Option<BackupEntry>, String> {
    let target = screensaver_path();
    if !target.exists() {
        return Ok(None);
    }
    let content = fs::read_to_string(&target)
        .map_err(|e| format!("cannot read {}: {}", target.display(), e))?;
    record_snapshot(&content, label, true)
}

pub fn stage_preview(art: &str) -> Result<PathBuf, String> {
    let path = runtime_dir().join("preview.txt");
    atomic_write(&path, art)?;
    Ok(path)
}

pub fn apply_screensaver(art: &str, label: &str) -> Result<(PathBuf, Option<BackupEntry>), String> {
    // 1. Preserve any existing screensaver.txt before overwriting it.
    let _ = backup_current("Previous screensaver")?;
    // 2. Atomically write the new screensaver.
    let target = screensaver_path();
    atomic_write(&target, art)?;
    // 3. Also record the newly applied screensaver immediately in History.
    let saved = record_snapshot(art, label, false)?;
    Ok((target, saved))
}

pub fn list_backups() -> Vec<BackupEntry> {
    let index = load_index();
    index
        .entries
        .into_iter()
        .filter(|e| safe_backup_path(&e.filename).is_ok_and(|p| p.exists()))
        .collect()
}

pub fn read_backup(id: &str) -> Result<(BackupEntry, String), String> {
    let entries = list_backups();
    let entry = entries
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("backup not found: {}", id))?;
    let path = safe_backup_path(&entry.filename)?;
    let art = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read backup {}: {}", path.display(), e))?;
    Ok((entry, art))
}

pub fn restore_backup(id: &str) -> Result<(PathBuf, BackupEntry), String> {
    let (entry, art) = read_backup(id)?;
    let _ = backup_current("Before restore")?;
    let target = screensaver_path();
    atomic_write(&target, &art)?;
    Ok((target, entry))
}

pub fn delete_backup(id: &str) -> Result<(), String> {
    let mut index = load_index();
    let Some(pos) = index.entries.iter().position(|e| e.id == id) else {
        return Err(format!("backup not found: {}", id));
    };
    let removed = index.entries.remove(pos);
    if let Ok(path) = safe_backup_path(&removed.filename) {
        let _ = fs::remove_file(path);
    }
    save_index(&index)?;
    Ok(())
}

fn stock_logo_path() -> Option<PathBuf> {
    if let Ok(omarchy_path) = std::env::var("OMARCHY_PATH") {
        let p = PathBuf::from(omarchy_path).join("logo.txt");
        if p.exists() {
            return Some(p);
        }
    }
    let fallback = PathBuf::from("/usr/share/omarchy/logo.txt");
    if fallback.exists() {
        return Some(fallback);
    }
    None
}

pub fn reset_stock() -> Result<Option<BackupEntry>, String> {
    let backed_up = backup_current("Before stock reset")?;
    let target = screensaver_path();
    if let Some(stock) = stock_logo_path() {
        let content = fs::read_to_string(&stock)
            .map_err(|e| format!("cannot read stock logo {}: {}", stock.display(), e))?;
        atomic_write(&target, &content)?;
    } else if target.exists() {
        fs::remove_file(&target)
            .map_err(|e| format!("cannot remove {}: {}", target.display(), e))?;
    }
    Ok(backed_up)
}
