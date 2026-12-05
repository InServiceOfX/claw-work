//! Open saved tabs in Firefox as new windows, leaving the tabs already open alone.

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::snapshot::Snapshot;

/// Browser invocations that open the selected saved windows.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct OpenPlan {
    /// Browser invocations, run in order: `--new-window` for the first tab of each window, then
    /// `--new-tab` for each further tab. No shell is involved.
    pub commands: Vec<Vec<String>>,
    pub windows: usize,
    pub tabs: usize,
    pub skipped: Vec<Skipped>,
}

/// A saved tab that is not opened. Numbers are 1-based.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Skipped {
    pub window: usize,
    pub tab: usize,
    pub url: String,
    pub reason: String,
}

/// `$FIREFOX_TABS_BROWSER` split on whitespace, else `firefox`.
pub fn browser_command() -> Result<Vec<String>, String> {
    match std::env::var("FIREFOX_TABS_BROWSER") {
        Ok(value) if !value.trim().is_empty() => {
            Ok(value.split_whitespace().map(String::from).collect())
        }
        Ok(_) | Err(std::env::VarError::NotPresent) => Ok(vec!["firefox".to_string()]),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err("FIREFOX_TABS_BROWSER is not valid UTF-8".into())
        }
    }
}

/// Why a URL must not be handed to the browser, if it must not.
pub fn rejection(url: &str) -> Option<&'static str> {
    let trimmed = url.trim();
    let scheme = trimmed
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if trimmed.is_empty() {
        Some("empty URL")
    } else if trimmed.starts_with('-') {
        Some("would be read as a command-line option")
    } else if trimmed.contains(':') && scheme == "javascript" {
        Some("javascript: URLs are never opened")
    } else if trimmed.contains(':') && scheme == "data" {
        Some("data: URLs are never opened")
    } else {
        None
    }
}

/// Plan one new window per selected saved window (`window` is 1-based; `None` means all).
pub fn plan(
    snapshot: &Snapshot,
    browser: &[String],
    window: Option<usize>,
) -> Result<OpenPlan, String> {
    if browser.is_empty() {
        return Err("empty browser command".into());
    }
    let count = snapshot.windows.len();
    let selected: Vec<usize> = match window {
        None => (0..count).collect(),
        Some(number) if (1..=count).contains(&number) => vec![number - 1],
        Some(number) => {
            return Err(format!(
                "window {number} does not exist; the snapshot has {count} windows"
            ));
        }
    };
    let invocation = |flag: &str, url: &str| -> Vec<String> {
        let mut command = browser.to_vec();
        command.push(flag.to_string());
        command.push(url.to_string());
        command
    };
    let mut plan = OpenPlan {
        commands: Vec::new(),
        windows: 0,
        tabs: 0,
        skipped: Vec::new(),
    };
    for index in selected {
        let mut opened = 0;
        for (tab_index, tab) in snapshot.windows[index].tabs.iter().enumerate() {
            if let Some(reason) = rejection(&tab.url) {
                plan.skipped.push(Skipped {
                    window: index + 1,
                    tab: tab_index + 1,
                    url: tab.url.clone(),
                    reason: reason.to_string(),
                });
                continue;
            }
            // Firefox applies `--new-window` only to the URL right after it, and a combined
            // `--new-window A --new-tab B` sends B to an older window (verified 2026-12-05).
            // Separate invocations in order put every tab into the window just opened.
            let flag = if opened == 0 {
                "--new-window"
            } else {
                "--new-tab"
            };
            plan.commands.push(invocation(flag, tab.url.trim()));
            opened += 1;
        }
        if opened > 0 {
            plan.tabs += opened;
            plan.windows += 1;
        }
    }
    Ok(plan)
}

/// How long an invocation may take to hand its URLs to a running Firefox.
const HAND_OFF: Duration = Duration::from_secs(5);
/// Pause after an invocation that started Firefox itself, so it can accept the next one.
const START_UP: Duration = Duration::from_secs(3);

/// Run the planned invocations in order, without a shell and with detached standard streams.
pub fn launch(plan: &OpenPlan) -> Result<(), String> {
    for command in &plan.commands {
        let mut child = Command::new(&command[0])
            .args(&command[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Its own process group: a Firefox started here outlives Ctrl+C or a closed terminal.
            .process_group(0)
            .spawn()
            .map_err(|error| format!("cannot run {}: {error}", command[0]))?;
        let started = Instant::now();
        loop {
            match child.try_wait().map_err(|error| error.to_string())? {
                Some(status) if status.success() => break,
                Some(status) => return Err(format!("{} exited with {status}", command[0])),
                None if started.elapsed() >= HAND_OFF => {
                    // No running Firefox took the request: this process is Firefox itself.
                    sleep(START_UP);
                    break;
                }
                None => sleep(Duration::from_millis(100)),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejections() {
        for bad in [
            "",
            "  ",
            "javascript:alert(1)",
            " JavaScript:x",
            "DATA:text/html,x",
            "-profile",
            "--new-instance",
        ] {
            assert!(rejection(bad).is_some(), "{bad:?}");
        }
        for good in [
            "https://example.com/a-b",
            "about:blank",
            "file:///tmp/x",
            "https://example.com/?q=javascript:",
        ] {
            assert!(rejection(good).is_none(), "{good:?}");
        }
    }
}
