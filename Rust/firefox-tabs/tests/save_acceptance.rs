//! Acceptance tests for user_stories/story__save_tabs_with_history.md.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, SystemTime};

use common::*;
use firefox_tabs::session::{HistoryEntry, Tab, Window};
use firefox_tabs::snapshot;
use serde_json::json;
use tempfile::TempDir;

fn entry(url: &str, title: &str) -> HistoryEntry {
    HistoryEntry {
        url: url.into(),
        title: title.into(),
    }
}

fn expected_windows() -> Vec<Window> {
    vec![
        Window {
            active_tab: 1,
            tabs: vec![
                Tab {
                    url: "https://example.org/a2".into(),
                    title: "A two".into(),
                    pinned: true,
                    current: 1,
                    history: vec![
                        entry("https://example.org/a1", "A one"),
                        entry("https://example.org/a2", "A two"),
                        entry("https://example.org/a3", "A three"),
                    ],
                },
                Tab {
                    url: "https://example.org/b".into(),
                    title: "B".into(),
                    pinned: false,
                    current: 0,
                    history: vec![entry("https://example.org/b", "B")],
                },
                Tab {
                    url: "https://example.org/typed".into(),
                    title: String::new(),
                    pinned: false,
                    current: 0,
                    history: vec![entry("https://example.org/typed", "")],
                },
            ],
        },
        Window {
            active_tab: 0,
            tabs: vec![Tab {
                url: "https://example.net/two".into(),
                title: "Net two".into(),
                pinned: false,
                current: 1,
                history: vec![
                    entry("https://example.net/one", "Net one"),
                    entry("https://example.net/two", "Net two"),
                ],
            }],
        },
    ]
}

#[test]
fn save_records_every_window_tab_and_history_in_order() {
    let (home, profile) = sample_home();
    let snaps = home.path().join("snaps");
    let out = json_stdout(&run(
        home.path(),
        &["save", "--dir", snaps.to_str().unwrap(), "--json"],
        &[],
    ));
    assert_eq!(out["windows"], 2);
    assert_eq!(out["tabs"], 4);
    assert_eq!(out["history_entries"], 7);

    let saved = snapshot::load(out["path"].as_str().unwrap().as_ref()).unwrap();
    assert_eq!(saved.format, "firefox-tabs/1");
    assert_eq!(saved.source, recovery(&profile).display().to_string());
    assert_eq!(saved.windows, expected_windows());
    assert!(
        saved.saved_at.ends_with('Z') && saved.saved_at.len() == 20,
        "{}",
        saved.saved_at
    );
}

#[test]
fn closed_tabs_closed_windows_and_frames_are_not_saved() {
    let (home, _) = sample_home();
    let snaps = home.path().join("snaps");
    let out = json_stdout(&run(
        home.path(),
        &["save", "--dir", snaps.to_str().unwrap(), "--json"],
        &[],
    ));
    let text = fs::read_to_string(out["path"].as_str().unwrap()).unwrap();
    for absent in ["closed-tab", "closed-window", "frame.example"] {
        assert!(!text.contains(absent), "{absent} was saved");
    }
}

#[test]
fn saving_never_changes_the_firefox_profile() {
    let (home, profile) = sample_home();
    fs::write(profile.join("sessionstore.jsonlz4"), b"not a session").unwrap();
    fs::write(profile.join("prefs.js"), b"user_pref(\"x\", 1);\n").unwrap();
    let root = profile.parent().unwrap().to_path_buf();
    let before = tree(&root);
    let snaps = home.path().join("snaps");
    let output = run(
        home.path(),
        &["save", "--dir", snaps.to_str().unwrap()],
        &[],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(tree(&root), before, "the profile changed");
}

#[test]
fn finds_snap_deb_and_flatpak_profiles() {
    for root in [SNAP_ROOT, DEB_ROOT, FLATPAK_ROOT] {
        let home = TempDir::new().unwrap();
        let profile = add_profile(home.path(), root, "p.default-release");
        write_mozlz4(&recovery(&profile), &sample_session());
        let snaps = home.path().join("snaps");
        let saved = json_stdout(&run(
            home.path(),
            &["save", "--dir", snaps.to_str().unwrap(), "--json"],
            &[],
        ));
        let snap = snapshot::load(saved["path"].as_str().unwrap().as_ref()).unwrap();
        assert_eq!(
            snap.source,
            recovery(&profile).display().to_string(),
            "root {root}"
        );
    }
}

#[test]
fn the_most_recently_used_installation_wins() {
    let home = TempDir::new().unwrap();
    let old = add_profile(home.path(), SNAP_ROOT, "old.default");
    let new = add_profile(home.path(), DEB_ROOT, "new.default");
    write_mozlz4(&recovery(&old), &sample_session());
    write_mozlz4(
        &recovery(&new),
        &json!({"windows": [{"tabs": [{"entries": [{"url": "https://example.com/new"}]}]}]}),
    );
    let past = SystemTime::now() - Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(recovery(&old))
        .unwrap()
        .set_modified(past)
        .unwrap();

    let snaps = home.path().join("snaps");
    let saved = json_stdout(&run(
        home.path(),
        &["save", "--dir", snaps.to_str().unwrap(), "--json"],
        &[],
    ));
    assert_eq!(saved["tabs"], 1);
}

#[test]
fn install_default_is_preferred_and_profile_flag_overrides() {
    let home = TempDir::new().unwrap();
    let root = home.path().join(DEB_ROOT);
    for name in ["marked", "installed", "other"] {
        fs::create_dir_all(root.join(name)).unwrap();
    }
    fs::write(
        root.join("profiles.ini"),
        "[Install4F96D1932A9F858E]\nDefault=installed\nLocked=1\n\n[Profile0]\nName=a\nIsRelative=1\nPath=marked\nDefault=1\n\n[Profile1]\nName=b\nIsRelative=1\nPath=installed\n",
    )
    .unwrap();
    let one_tab = |url: &str| json!({"windows": [{"tabs": [{"entries": [{"url": url}]}]}]});
    write_mozlz4(
        &recovery(&root.join("marked")),
        &one_tab("https://example.com/marked"),
    );
    write_mozlz4(
        &recovery(&root.join("installed")),
        &one_tab("https://example.com/installed"),
    );
    write_mozlz4(
        &recovery(&root.join("other")),
        &one_tab("https://example.com/other"),
    );
    let snaps = home.path().join("snaps");
    let dir = snaps.to_str().unwrap();

    run(home.path(), &["save", "--dir", dir, "--name", "auto"], &[]);
    let shown = stdout(&run(home.path(), &["show", "auto", "--dir", dir], &[]));
    assert!(shown.contains("https://example.com/installed"), "{shown}");

    let other = root.join("other");
    run(
        home.path(),
        &[
            "save",
            "--dir",
            dir,
            "--name",
            "chosen",
            "--profile",
            other.to_str().unwrap(),
        ],
        &[],
    );
    let shown = stdout(&run(home.path(), &["show", "chosen", "--dir", dir], &[]));
    assert!(shown.contains("https://example.com/other"), "{shown}");
}

#[test]
fn newest_session_file_is_read_and_a_damaged_one_falls_back_to_the_backup() {
    let (home, profile) = sample_home();
    let snaps = home.path().join("snaps");
    let dir = snaps.to_str().unwrap();
    // Firefox was closed after the last recovery write: sessionstore.jsonlz4 is newer.
    let closed =
        json!({"windows": [{"tabs": [{"entries": [{"url": "https://example.com/at-exit"}]}]}]});
    write_mozlz4(&profile.join("sessionstore.jsonlz4"), &closed);
    let past = SystemTime::now() - Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(recovery(&profile))
        .unwrap()
        .set_modified(past)
        .unwrap();
    let saved = json_stdout(&run(home.path(), &["save", "--dir", dir, "--json"], &[]));
    assert_eq!(saved["tabs"], 1);

    // Both primary files damaged: Firefox's backup copy is used.
    fs::write(profile.join("sessionstore.jsonlz4"), b"mozLz40\0garbage").unwrap();
    fs::write(recovery(&profile), b"truncated").unwrap();
    write_mozlz4(
        &profile.join("sessionstore-backups/recovery.baklz4"),
        &sample_session(),
    );
    let saved = json_stdout(&run(home.path(), &["save", "--dir", dir, "--json"], &[]));
    assert_eq!(saved["tabs"], 4);
}

#[test]
fn missing_or_damaged_sessions_fail_clearly() {
    let empty_home = TempDir::new().unwrap();
    let output = run(
        empty_home.path(),
        &[
            "save",
            "--dir",
            empty_home.path().join("s").to_str().unwrap(),
        ],
        &[],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("--profile"), "{}", stderr(&output));
    assert!(!empty_home.path().join("s").exists());

    let (home, profile) = sample_home();
    fs::write(recovery(&profile), b"mozLz40\0\x10\0\0\0broken").unwrap();
    let output = run(
        home.path(),
        &["save", "--dir", home.path().join("s").to_str().unwrap()],
        &[],
    );
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(
        message.starts_with("firefox-tabs: ") && message.contains("recovery.jsonlz4"),
        "{message}"
    );
}

#[test]
fn snapshots_are_private_and_never_overwritten() {
    let (home, _) = sample_home();
    let snaps = home.path().join("snaps");
    let dir = snaps.to_str().unwrap();
    let first = json_stdout(&run(
        home.path(),
        &["save", "--dir", dir, "--name", "same", "--json"],
        &[],
    ));
    let second = json_stdout(&run(
        home.path(),
        &["save", "--dir", dir, "--name", "same", "--json"],
        &[],
    ));
    assert_ne!(first["path"], second["path"]);
    assert_eq!(
        fs::metadata(&snaps).unwrap().permissions().mode() & 0o777,
        0o700
    );
    for saved in [&first, &second] {
        let path = saved["path"].as_str().unwrap();
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(path.ends_with(".json") && path.contains("-same"), "{path}");
    }
    let leftovers: Vec<_> = fs::read_dir(&snaps)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "temporary files left behind");
}

#[test]
fn a_missing_parent_directory_is_never_created() {
    let (home, _) = sample_home();
    let unmounted = home.path().join("media/drive/missing/snaps");
    let output = run(
        home.path(),
        &["save", "--dir", unmounted.to_str().unwrap()],
        &[],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("does not exist"),
        "{}",
        stderr(&output)
    );
    assert!(!home.path().join("media").exists());
}

#[test]
fn invalid_names_are_rejected_before_writing() {
    let (home, _) = sample_home();
    let snaps = home.path().join("snaps");
    for bad in ["../escape", "a/b", ".hidden", "with space"] {
        let output = run(
            home.path(),
            &["save", "--dir", snaps.to_str().unwrap(), "--name", bad],
            &[],
        );
        assert_eq!(output.status.code(), Some(1), "{bad}");
    }
    assert!(!snaps.exists());
    assert!(!home.path().join("escape").exists());
}

#[test]
fn default_directory_follows_environment() {
    let (home, _) = sample_home();
    let explicit = home.path().join("explicit");
    run(
        home.path(),
        &["save"],
        &[("FIREFOX_TABS_DIR", explicit.to_str().unwrap())],
    );
    assert_eq!(fs::read_dir(&explicit).unwrap().count(), 1);

    let xdg = home.path().join("xdg");
    fs::create_dir(&xdg).unwrap();
    run(
        home.path(),
        &["save"],
        &[("XDG_DATA_HOME", xdg.to_str().unwrap())],
    );
    assert_eq!(fs::read_dir(xdg.join("firefox-tabs")).unwrap().count(), 1);

    fs::create_dir_all(home.path().join(".local/share")).unwrap();
    run(home.path(), &["save"], &[]);
    assert_eq!(
        fs::read_dir(home.path().join(".local/share/firefox-tabs"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn list_and_show_find_snapshots_for_people_and_agents() {
    let (home, _) = sample_home();
    let snaps = home.path().join("snaps");
    let dir = snaps.to_str().unwrap();
    let first = json_stdout(&run(
        home.path(),
        &["save", "--dir", dir, "--name", "research", "--json"],
        &[],
    ));
    std::thread::sleep(Duration::from_millis(1100));
    let second = json_stdout(&run(home.path(), &["save", "--dir", dir, "--json"], &[]));
    fs::write(snaps.join("notes.json"), b"{\"not\": \"a snapshot\"}").unwrap();

    let listed_output = run(home.path(), &["list", "--dir", dir, "--json"], &[]);
    assert!(
        stderr(&listed_output).contains("notes.json"),
        "{}",
        stderr(&listed_output)
    );
    let listed = json_stdout(&listed_output);
    let paths: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        [
            first["path"].as_str().unwrap(),
            second["path"].as_str().unwrap()
        ]
    );
    assert_eq!(listed[0]["name"], "research");
    assert_eq!(listed[0]["tabs"], 4);

    let latest = json_stdout(&run(home.path(), &["show", "--dir", dir, "--json"], &[]));
    assert_eq!(
        latest,
        serde_json::from_str::<serde_json::Value>(
            &fs::read_to_string(second["path"].as_str().unwrap()).unwrap()
        )
        .unwrap()
    );
    let by_name = json_stdout(&run(
        home.path(),
        &["show", "research", "--dir", dir, "--json"],
        &[],
    ));
    assert_eq!(by_name["name"], "research");

    let text = stdout(&run(home.path(), &["show", "research", "--dir", dir], &[]));
    for expected in [
        "Window 1 (3 tabs)",
        "A two [pinned]",
        "B [active]",
        "history: 1 back, 1 forward",
        ">  2  https://example.org/a2",
        "Window 2 (1 tabs)",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in\n{text}");
    }

    let missing = run(home.path(), &["show", "nothing-here", "--dir", dir], &[]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("firefox-tabs list"));
}
