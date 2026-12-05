//! Find the Firefox profile whose session should be saved.
//!
//! Firefox on Linux keeps its profiles under one of three data roots, depending on how it was
//! installed. Each root has a `profiles.ini` naming the default profile. This module only reads.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Firefox data roots for the snap, .deb/tarball and Flatpak installations, in that order.
pub fn firefox_roots(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join("snap/firefox/common/.mozilla/firefox"),
        home.join(".mozilla/firefox"),
        home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
    ]
}

/// The default profile directory named by `root/profiles.ini`, if it exists.
///
/// Preference: the `Default=` path of an `[Install…]` section, then the `[Profile…]` section
/// with `Default=1`, then the first `[Profile…]` section.
pub fn default_profile_in(root: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(root.join("profiles.ini")).ok()?;
    let mut install_default: Option<String> = None;
    let mut marked_default: Option<String> = None;
    let mut first_profile: Option<String> = None;

    let mut section = String::new();
    let mut path: Option<String> = None;
    let mut is_default = false;
    let mut close_section = |section: &str, path: &Option<String>, is_default: bool| {
        if section.starts_with("Profile") {
            if first_profile.is_none() {
                first_profile.clone_from(path);
            }
            if is_default && marked_default.is_none() {
                marked_default.clone_from(path);
            }
        }
    };
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            close_section(&section, &path, is_default);
            section = name.to_string();
            path = None;
            is_default = false;
        } else if let Some(value) = line.strip_prefix("Path=") {
            path = Some(value.to_string());
        } else if let Some(value) = line.strip_prefix("Default=") {
            if section.starts_with("Install") {
                if install_default.is_none() {
                    install_default = Some(value.to_string());
                }
            } else if value == "1" {
                is_default = true;
            }
        }
    }
    close_section(&section, &path, is_default);

    [install_default, marked_default, first_profile]
        .into_iter()
        .flatten()
        .map(|value| {
            let candidate = PathBuf::from(value);
            if candidate.is_absolute() {
                candidate
            } else {
                root.join(candidate)
            }
        })
        .find(|candidate| candidate.is_dir())
}

/// Newest modification time among the profile's session files.
fn newest_session_time(profile: &Path) -> Option<SystemTime> {
    [
        profile.join("sessionstore-backups/recovery.jsonlz4"),
        profile.join("sessionstore.jsonlz4"),
    ]
    .iter()
    .filter_map(|path| fs::metadata(path).and_then(|meta| meta.modified()).ok())
    .max()
}

/// The default profile across all roots: the one with the most recently written session file,
/// else the first root (in [`firefox_roots`] order) that has a default profile.
pub fn find_default_profile(home: &Path) -> Result<PathBuf, String> {
    let roots = firefox_roots(home);
    let profiles: Vec<PathBuf> = roots
        .iter()
        .filter_map(|root| default_profile_in(root))
        .collect();
    let mut best: Option<(SystemTime, &PathBuf)> = None;
    for profile in &profiles {
        if let Some(time) = newest_session_time(profile) {
            if best.is_none_or(|(best_time, _)| time > best_time) {
                best = Some((time, profile));
            }
        }
    }
    if let Some((_, profile)) = best {
        return Ok(profile.clone());
    }
    profiles.into_iter().next().ok_or_else(|| {
        let searched: Vec<String> = roots
            .iter()
            .map(|root| root.display().to_string())
            .collect();
        format!(
            "no Firefox profile found (searched {}); pass --profile DIR",
            searched.join(", ")
        )
    })
}
