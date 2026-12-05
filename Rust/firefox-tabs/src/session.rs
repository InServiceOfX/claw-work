//! Read Firefox's session store: open windows, their tabs, and each tab's back/forward history.
//!
//! While Firefox runs it rewrites `sessionstore-backups/recovery.jsonlz4` (keeping the previous
//! copy as `recovery.baklz4`); at exit it writes `sessionstore.jsonlz4`. All three use the
//! "mozlz4" container: the magic `mozLz40\0`, the uncompressed length as a little-endian u32,
//! then one LZ4 block holding JSON.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const MOZLZ4_MAGIC: &[u8; 8] = b"mozLz40\0";

/// One page in a tab's back/forward list.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
}

/// One tab. `url` and `title` repeat `history[current]`, the page the tab shows.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Tab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    /// Zero-based position of the page shown; entries before it are Back, after it Forward.
    pub current: usize,
    /// Oldest first.
    pub history: Vec<HistoryEntry>,
}

/// One window with its tabs in order.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Window {
    /// Zero-based index of the selected tab.
    pub active_tab: usize,
    pub tabs: Vec<Tab>,
}

/// Decompress a mozlz4 file.
pub fn decode_mozlz4(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let payload = bytes
        .strip_prefix(MOZLZ4_MAGIC.as_slice())
        .ok_or("not a mozlz4 file (wrong magic)")?;
    lz4_flex::block::decompress_size_prepended(payload)
        .map_err(|error| format!("damaged mozlz4 data: {error}"))
}

/// Compress data into the mozlz4 container.
pub fn encode_mozlz4(data: &[u8]) -> Vec<u8> {
    let mut out = MOZLZ4_MAGIC.to_vec();
    out.extend(lz4_flex::block::compress_prepend_size(data));
    out
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn parse_tab(tab: &Value) -> Tab {
    let mut history: Vec<HistoryEntry> = tab["entries"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| HistoryEntry {
                    url: text(&entry["url"]),
                    title: text(&entry["title"]),
                })
                .collect()
        })
        .unwrap_or_default();
    if history.is_empty() {
        let typed = text(&tab["userTypedValue"]);
        let url = if typed.is_empty() {
            "about:blank".to_string()
        } else {
            typed
        };
        history.push(HistoryEntry {
            url,
            title: String::new(),
        });
    }
    let last = history.len() - 1;
    let current = match tab["index"].as_u64() {
        Some(index) => (index as usize).saturating_sub(1).min(last),
        None => last,
    };
    Tab {
        url: history[current].url.clone(),
        title: history[current].title.clone(),
        pinned: tab["pinned"].as_bool() == Some(true),
        current,
        history,
    }
}

/// Open windows and tabs of a decompressed session (closed windows and tabs are left out).
pub fn parse_session(json: &[u8]) -> Result<Vec<Window>, String> {
    let session: Value =
        serde_json::from_slice(json).map_err(|error| format!("not valid JSON: {error}"))?;
    let windows = session["windows"]
        .as_array()
        .ok_or("no \"windows\" list in the session")?;
    Ok(windows
        .iter()
        .map(|window| {
            let tabs: Vec<Tab> = window["tabs"]
                .as_array()
                .map(|tabs| tabs.iter().map(parse_tab).collect())
                .unwrap_or_default();
            let selected = window["selected"].as_u64().unwrap_or(1) as usize;
            let active_tab = selected.saturating_sub(1).min(tabs.len().saturating_sub(1));
            Window { active_tab, tabs }
        })
        .collect())
}

/// Read the current session of a profile, returning the windows and the file they came from.
///
/// Order: `recovery.jsonlz4` and `sessionstore.jsonlz4`, newest first, then `recovery.baklz4`.
pub fn read_profile_session(profile: &Path) -> Result<(Vec<Window>, PathBuf), String> {
    let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let mut primary: Vec<(Option<SystemTime>, PathBuf)> = [
        profile.join("sessionstore-backups/recovery.jsonlz4"),
        profile.join("sessionstore.jsonlz4"),
    ]
    .into_iter()
    .map(|path| (modified(&path), path))
    .collect();
    primary.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    let candidates = primary
        .into_iter()
        .map(|(_, path)| path)
        .chain([profile.join("sessionstore-backups/recovery.baklz4")]);

    let mut failures = Vec::new();
    for path in candidates {
        let result = fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| decode_mozlz4(&bytes))
            .and_then(|json| parse_session(&json));
        match result {
            Ok(windows) => return Ok((windows, path)),
            Err(error) => failures.push(format!("{}: {error}", path.display())),
        }
    }
    Err(format!(
        "no readable Firefox session in {} ({})",
        profile.display(),
        failures.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mozlz4_round_trip() {
        let data = br#"{"windows":[]}"#.repeat(100);
        assert_eq!(decode_mozlz4(&encode_mozlz4(&data)).unwrap(), data);
    }

    #[test]
    fn mozlz4_rejects_wrong_magic_and_truncation() {
        assert!(decode_mozlz4(b"notmozlz").is_err());
        let encoded = encode_mozlz4(&b"x".repeat(1000));
        assert!(decode_mozlz4(&encoded[..encoded.len() - 3]).is_err());
    }
}
