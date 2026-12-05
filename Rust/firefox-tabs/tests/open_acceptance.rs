//! Acceptance tests for user_stories/story__reopen_saved_tabs.md. A fake browser records every
//! invocation; real Firefox is never started.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::*;
use serde_json::json;
use tempfile::TempDir;

fn tab(url: &str) -> serde_json::Value {
    json!({"url": url, "title": "", "pinned": false, "current": 0, "history": [{"url": url, "title": ""}]})
}

/// A snapshot directory with one hand-written snapshot named `mixed`.
fn snapshot_dir(home: &Path) -> PathBuf {
    let dir = home.join("snaps");
    fs::create_dir(&dir).unwrap();
    let snapshot = json!({
        "format": "firefox-tabs/1",
        "saved_at": "2026-12-01T00:00:00Z",
        "name": "mixed",
        "source": "synthetic",
        "windows": [
            {"active_tab": 0, "tabs": [
                tab("https://example.org/one"),
                tab("javascript:alert(1)"),
                tab("https://example.org/two"),
                tab(" DATA:text/html,<b>x</b>"),
                tab("--new-instance"),
                tab("https://example.org/three")
            ]},
            {"active_tab": 0, "tabs": [tab("https://example.net/only")]},
            {"active_tab": 0, "tabs": [tab("data:,nothing-openable")]}
        ]
    });
    fs::write(
        dir.join("20261201T000000Z-mixed.json"),
        serde_json::to_vec_pretty(&snapshot).unwrap(),
    )
    .unwrap();
    dir
}

/// One recorded invocation (the fake browser records its arguments, not its own path).
fn call(flag: &str, url: &str) -> Vec<String> {
    vec![flag.to_string(), url.to_string()]
}

#[test]
fn open_makes_one_new_window_per_saved_window_in_order() {
    let home = TempDir::new().unwrap();
    let dir = snapshot_dir(home.path());
    let (browser, log) = fake_browser(home.path());
    let output = run(
        home.path(),
        &["open", "--dir", dir.to_str().unwrap()],
        &[("FIREFOX_TABS_BROWSER", browser.to_str().unwrap())],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        browser_calls(&log),
        vec![
            call("--new-window", "https://example.org/one"),
            call("--new-tab", "https://example.org/two"),
            call("--new-tab", "https://example.org/three"),
            call("--new-window", "https://example.net/only"),
        ]
    );
    let text = stdout(&output);
    assert!(text.contains("Opened 4 tabs in 2 new windows"), "{text}");
}

#[test]
fn unsafe_urls_never_reach_the_browser_and_are_reported() {
    let home = TempDir::new().unwrap();
    let dir = snapshot_dir(home.path());
    let (browser, log) = fake_browser(home.path());
    let report = json_stdout(&run(
        home.path(),
        &["open", "mixed", "--dir", dir.to_str().unwrap(), "--json"],
        &[("FIREFOX_TABS_BROWSER", browser.to_str().unwrap())],
    ));
    let passed: Vec<String> = browser_calls(&log).into_iter().flatten().collect();
    for forbidden in ["javascript:", "DATA:", "data:", "--new-instance"] {
        assert!(
            !passed.iter().any(|arg| arg.contains(forbidden)),
            "{forbidden} reached the browser: {passed:?}"
        );
    }
    let skipped: Vec<(u64, u64)> = report["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["window"].as_u64().unwrap(),
                item["tab"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(skipped, [(1, 2), (1, 4), (1, 5), (3, 1)]);
    assert_eq!(report["windows"], 2);
    assert_eq!(report["tabs"], 4);
    assert_eq!(report["dry_run"], false);
}

#[test]
fn invocations_only_ask_for_new_windows_and_tabs() {
    let home = TempDir::new().unwrap();
    let dir = snapshot_dir(home.path());
    let (browser, log) = fake_browser(home.path());
    run(
        home.path(),
        &["open", "--dir", dir.to_str().unwrap()],
        &[("FIREFOX_TABS_BROWSER", browser.to_str().unwrap())],
    );
    for invocation in browser_calls(&log) {
        assert_eq!(invocation.len(), 2, "{invocation:?}");
        assert!(
            ["--new-window", "--new-tab"].contains(&invocation[0].as_str()),
            "{invocation:?}"
        );
        assert!(!invocation[1].starts_with('-'), "{invocation:?}");
    }
}

#[test]
fn window_option_opens_only_that_window_and_checks_its_range() {
    let home = TempDir::new().unwrap();
    let dir = snapshot_dir(home.path());
    let (browser, log) = fake_browser(home.path());
    let env = [("FIREFOX_TABS_BROWSER", browser.to_str().unwrap())];
    let output = run(
        home.path(),
        &["open", "--window", "2", "--dir", dir.to_str().unwrap()],
        &env,
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        browser_calls(&log),
        vec![call("--new-window", "https://example.net/only")]
    );

    fs::remove_file(&log).unwrap();
    let output = run(
        home.path(),
        &["open", "--window", "4", "--dir", dir.to_str().unwrap()],
        &env,
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("has 3 windows"),
        "{}",
        stderr(&output)
    );
    assert!(browser_calls(&log).is_empty());
}

#[test]
fn dry_run_and_other_commands_never_launch_the_browser() {
    let (home, _) = sample_home();
    let dir = snapshot_dir(home.path());
    let (browser, log) = fake_browser(home.path());
    let env = [("FIREFOX_TABS_BROWSER", browser.to_str().unwrap())];
    let d = dir.to_str().unwrap();

    let report = json_stdout(&run(
        home.path(),
        &["open", "--dry-run", "--dir", d, "--json"],
        &env,
    ));
    assert_eq!(report["dry_run"], true);
    assert_eq!(report["commands"].as_array().unwrap().len(), 4);
    let text = stdout(&run(home.path(), &["open", "--dry-run", "--dir", d], &env));
    assert!(
        text.contains("Would open 4 tabs in 2 new windows"),
        "{text}"
    );

    for args in [
        vec!["save", "--dir", d],
        vec!["list", "--dir", d],
        vec!["show", "--dir", d],
    ] {
        let output = run(home.path(), &args, &env);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
    }
    assert!(browser_calls(&log).is_empty(), "the browser was launched");
}

#[test]
fn open_accepts_a_path_and_reports_a_failing_browser() {
    let home = TempDir::new().unwrap();
    let dir = snapshot_dir(home.path());
    let (browser, log) = fake_browser(home.path());
    let path = dir.join("20261201T000000Z-mixed.json");
    let output = run(
        home.path(),
        &["open", path.to_str().unwrap(), "--window", "2"],
        &[
            ("FIREFOX_TABS_BROWSER", browser.to_str().unwrap()),
            ("FAKE_EXIT", "3"),
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("exited with"),
        "{}",
        stderr(&output)
    );
    assert_eq!(browser_calls(&log).len(), 1);
}

#[test]
fn a_saved_session_round_trips_into_open() {
    let (home, _) = sample_home();
    let (browser, log) = fake_browser(home.path());
    let d = home.path().join("snaps");
    let env = [("FIREFOX_TABS_BROWSER", browser.to_str().unwrap())];
    run(home.path(), &["save", "--dir", d.to_str().unwrap()], &env);
    let output = run(home.path(), &["open", "--dir", d.to_str().unwrap()], &env);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        browser_calls(&log),
        vec![
            call("--new-window", "https://example.org/a2"),
            call("--new-tab", "https://example.org/b"),
            call("--new-tab", "https://example.org/typed"),
            call("--new-window", "https://example.net/two"),
        ]
    );
}
