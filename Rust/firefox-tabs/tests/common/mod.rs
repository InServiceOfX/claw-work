//! Shared fixtures: synthetic Firefox homes and profiles, and a fake browser that records its
//! arguments. No real Firefox profile or real URL is used.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};
use tempfile::TempDir;

pub const SNAP_ROOT: &str = "snap/firefox/common/.mozilla/firefox";
pub const DEB_ROOT: &str = ".mozilla/firefox";
pub const FLATPAK_ROOT: &str = ".var/app/org.mozilla.firefox/.mozilla/firefox";

/// Two windows. Window 1: a pinned tab with three history entries showing the second, a tab
/// with a nested frame entry, and a tab with no entries but a typed URL; selected tab 2; one
/// closed tab. Window 2: one tab without an `index`. Plus one closed window.
pub fn sample_session() -> Value {
    json!({
        "version": ["sessionrestore", 1],
        "windows": [
            {
                "selected": 2,
                "tabs": [
                    {
                        "entries": [
                            {"url": "https://example.org/a1", "title": "A one"},
                            {"url": "https://example.org/a2", "title": "A two"},
                            {"url": "https://example.org/a3", "title": "A three"}
                        ],
                        "index": 2,
                        "pinned": true
                    },
                    {
                        "entries": [
                            {"url": "https://example.org/b", "title": "B",
                             "children": [{"url": "https://frame.example/inner", "title": "frame"}]}
                        ],
                        "index": 1
                    },
                    {"entries": [], "userTypedValue": "https://example.org/typed"}
                ],
                "_closedTabs": [{"state": {"entries": [{"url": "https://example.org/closed-tab"}]}}]
            },
            {
                "selected": 1,
                "tabs": [
                    {"entries": [
                        {"url": "https://example.net/one", "title": "Net one"},
                        {"url": "https://example.net/two", "title": "Net two"}
                    ]}
                ]
            }
        ],
        "_closedWindows": [{"tabs": [{"entries": [{"url": "https://example.org/closed-window"}]}]}]
    })
}

pub fn write_mozlz4(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let json = serde_json::to_vec(value).unwrap();
    fs::write(path, firefox_tabs::session::encode_mozlz4(&json)).unwrap();
}

/// Create `root/<name>` and a `profiles.ini` marking it as the default profile.
pub fn add_profile(home: &Path, root: &str, name: &str) -> PathBuf {
    let root = home.join(root);
    let profile = root.join(name);
    fs::create_dir_all(&profile).unwrap();
    fs::write(
        root.join("profiles.ini"),
        format!("[Profile0]\nName=default\nIsRelative=1\nPath={name}\nDefault=1\n\n[General]\nStartWithLastProfile=1\n"),
    )
    .unwrap();
    profile
}

pub fn recovery(profile: &Path) -> PathBuf {
    profile.join("sessionstore-backups/recovery.jsonlz4")
}

/// A home with a snap profile whose running session is `sample_session()`.
pub fn sample_home() -> (TempDir, PathBuf) {
    let home = TempDir::new().unwrap();
    let profile = add_profile(home.path(), SNAP_ROOT, "abcd1234.default");
    write_mozlz4(&recovery(&profile), &sample_session());
    (home, profile)
}

/// Run the binary with a clean, test-controlled environment.
pub fn run(home: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_firefox-tabs"));
    command
        .args(args)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home);
    for (key, value) in extra_env {
        command.env(key, value);
    }
    command.output().unwrap()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

pub fn json_stdout(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "command failed: {}",
        stderr(output)
    );
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("bad JSON ({error}): {}", stdout(output)))
}

/// Every file under `dir` with its bytes, for before/after comparison.
pub fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path.clone());
                files.insert(path, Vec::new());
            } else {
                files.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    files
}

/// A fake browser: appends one line per call, arguments separated by U+001F, to `log`; exits
/// with `$FAKE_EXIT` (default 0).
pub fn fake_browser(dir: &Path) -> (PathBuf, PathBuf) {
    let script = dir.join("fake-firefox");
    let log = dir.join("browser.log");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nfor arg in \"$@\"; do printf '%s\\037' \"$arg\" >> '{log}'; done\nprintf '\\n' >> '{log}'\nexit ${{FAKE_EXIT:-0}}\n",
            log = log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    (script, log)
}

/// Calls recorded by [`fake_browser`]; empty when it never ran.
pub fn browser_calls(log: &Path) -> Vec<Vec<String>> {
    match fs::read_to_string(log) {
        Ok(text) => text
            .lines()
            .map(|line| {
                line.split('\u{1f}')
                    .filter(|arg| !arg.is_empty())
                    .map(String::from)
                    .collect()
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}
