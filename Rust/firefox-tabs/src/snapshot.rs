//! Private snapshot files: storage, lookup and a readable rendering.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::session::Window;

/// Format tag written into every snapshot.
pub const FORMAT: &str = "firefox-tabs/1";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub format: String,
    /// RFC 3339 UTC, e.g. `2026-12-05T22:34:00Z`.
    pub saved_at: String,
    pub name: Option<String>,
    /// The session file that was read.
    pub source: String,
    pub windows: Vec<Window>,
}

/// One snapshot as listed by [`list`].
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Listed {
    pub file: String,
    pub path: PathBuf,
    pub saved_at: String,
    pub name: Option<String>,
    pub windows: usize,
    pub tabs: usize,
}

impl Snapshot {
    pub fn tab_count(&self) -> usize {
        self.windows.iter().map(|window| window.tabs.len()).sum()
    }

    pub fn history_count(&self) -> usize {
        self.windows
            .iter()
            .flat_map(|window| &window.tabs)
            .map(|tab| tab.history.len())
            .sum()
    }
}

/// `$FIREFOX_TABS_DIR`, else `$XDG_DATA_HOME/firefox-tabs`, else `$HOME/.local/share/firefox-tabs`.
pub fn default_dir() -> Result<PathBuf, String> {
    let nonempty = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(dir) = nonempty("FIREFOX_TABS_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if let Some(data) = nonempty("XDG_DATA_HOME") {
        return Ok(PathBuf::from(data).join("firefox-tabs"));
    }
    let home = nonempty("HOME").ok_or("HOME is not set; pass --dir")?;
    Ok(PathBuf::from(home).join(".local/share/firefox-tabs"))
}

/// Names: 1 to 64 of ASCII letters, digits, `.`, `_`, `-`; not starting with `.` or `-`.
pub fn validate_name(name: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let valid = (1..=64).contains(&name.len())
        && name.chars().all(allowed)
        && !name.starts_with('.')
        && !name.starts_with('-');
    if valid {
        Ok(())
    } else {
        Err(format!(
            "invalid snapshot name {name:?}: use 1 to 64 letters, digits, '.', '_' or '-', not starting with '.' or '-'"
        ))
    }
}

/// Gregorian date of a day count since 1970-01-01 (H. Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// RFC 3339 UTC timestamp of Unix seconds.
pub fn rfc3339(unix: u64) -> String {
    let (year, month, day) = civil_from_days((unix / 86_400) as i64);
    let second_of_day = unix % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        second_of_day / 3600,
        second_of_day % 3600 / 60,
        second_of_day % 60
    )
}

pub fn new_snapshot(
    windows: Vec<Window>,
    name: Option<String>,
    source: &Path,
    now_unix: u64,
) -> Snapshot {
    Snapshot {
        format: FORMAT.to_string(),
        saved_at: rfc3339(now_unix),
        name,
        source: source.display().to_string(),
        windows,
    }
}

/// Create `dir` (mode 0700) if missing, but never a missing parent of it.
fn ensure_dir(dir: &Path) -> Result<(), String> {
    if dir.is_dir() {
        return Ok(());
    }
    let parent = dir
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !parent.is_dir() {
        return Err(format!(
            "cannot create {}: its parent directory {} does not exist (is a drive unmounted?)",
            dir.display(),
            parent.display()
        ));
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))
}

/// Write a new snapshot file; never overwrites. Returns its path.
pub fn save(dir: &Path, snapshot: &Snapshot) -> Result<PathBuf, String> {
    if let Some(name) = &snapshot.name {
        validate_name(name)?;
    }
    ensure_dir(dir)?;
    let stamp: String = snapshot
        .saved_at
        .chars()
        .filter(|c| *c != '-' && *c != ':')
        .collect();
    let base = match &snapshot.name {
        Some(name) => format!("{stamp}-{name}"),
        None => stamp,
    };
    let mut body = serde_json::to_string_pretty(snapshot).map_err(|error| error.to_string())?;
    body.push('\n');

    let temporary = dir.join(format!(".{base}.partial"));
    let write = || -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()
    };
    if let Err(error) = write() {
        let _ = fs::remove_file(&temporary);
        return Err(format!("cannot write {}: {error}", temporary.display()));
    }
    for attempt in 1.. {
        let file_name = if attempt == 1 {
            format!("{base}.json")
        } else {
            format!("{base}-{attempt}.json")
        };
        let target = dir.join(file_name);
        // hard_link fails if the target exists, so an existing snapshot is never replaced.
        match fs::hard_link(&temporary, &target) {
            Ok(()) => {
                let _ = fs::remove_file(&temporary);
                return Ok(target);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            // Filesystems without hard links (exFAT, some network mounts): check, then rename.
            Err(_) if !target.exists() && fs::rename(&temporary, &target).is_ok() => {
                return Ok(target)
            }
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                return Err(format!("cannot write {}: {error}", target.display()));
            }
        }
    }
    unreachable!("the attempt loop only ends by returning")
}

pub fn load(path: &Path) -> Result<Snapshot, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let snapshot: Snapshot = serde_json::from_str(&text)
        .map_err(|error| format!("{} is not a firefox-tabs snapshot: {error}", path.display()))?;
    if snapshot.format != FORMAT {
        return Err(format!(
            "{} has unsupported format {:?}",
            path.display(),
            snapshot.format
        ));
    }
    Ok(snapshot)
}

/// Snapshots in `dir`, oldest first, plus one warning per unreadable `.json` file.
pub fn list(dir: &Path) -> Result<(Vec<Listed>, Vec<String>), String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), Vec::new()))
        }
        Err(error) => return Err(format!("cannot read {}: {error}", dir.display())),
    };
    let mut listed = Vec::new();
    let mut warnings = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let file = entry.file_name().to_string_lossy().into_owned();
        if file.starts_with('.') || path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        match load(&path) {
            Ok(snapshot) => listed.push(Listed {
                windows: snapshot.windows.len(),
                tabs: snapshot.tab_count(),
                saved_at: snapshot.saved_at,
                name: snapshot.name,
                file,
                path,
            }),
            Err(error) => warnings.push(format!("skipped {error}")),
        }
    }
    listed.sort_by(|a, b| {
        a.saved_at
            .cmp(&b.saved_at)
            .then_with(|| a.file.cmp(&b.file))
    });
    Ok((listed, warnings))
}

/// `latest`, an existing path, a file name in `dir`, or a snapshot name (newest wins).
pub fn resolve(dir: &Path, selector: &str) -> Result<PathBuf, String> {
    let as_path = Path::new(selector);
    if selector != "latest" && as_path.is_file() {
        return Ok(as_path.to_path_buf());
    }
    let (listed, _) = list(dir)?;
    let found = if selector == "latest" {
        listed.last()
    } else {
        listed
            .iter()
            .find(|item| item.file == selector || item.file == format!("{selector}.json"))
            .or_else(|| {
                listed
                    .iter()
                    .rev()
                    .find(|item| item.name.as_deref() == Some(selector))
            })
    };
    found.map(|item| item.path.clone()).ok_or_else(|| {
        if listed.is_empty() {
            format!(
                "no snapshots in {}; run `firefox-tabs save` first",
                dir.display()
            )
        } else {
            format!(
                "no snapshot {selector:?} in {}; run `firefox-tabs list`",
                dir.display()
            )
        }
    })
}

/// Readable text: windows numbered from 1, tabs with title and URL, history with `>` at the
/// page shown.
pub fn render_text(snapshot: &Snapshot) -> String {
    let mut out = format!("Snapshot saved {}", snapshot.saved_at);
    if let Some(name) = &snapshot.name {
        out.push_str(&format!(" ({name})"));
    }
    out.push_str(&format!(
        "\n{} windows, {} tabs, {} history entries\n",
        snapshot.windows.len(),
        snapshot.tab_count(),
        snapshot.history_count()
    ));
    for (window_number, window) in snapshot.windows.iter().enumerate() {
        out.push_str(&format!(
            "\nWindow {} ({} tabs)\n",
            window_number + 1,
            window.tabs.len()
        ));
        for (tab_number, tab) in window.tabs.iter().enumerate() {
            let mut markers = String::new();
            if tab.pinned {
                markers.push_str(" [pinned]");
            }
            if tab_number == window.active_tab {
                markers.push_str(" [active]");
            }
            let title = if tab.title.is_empty() {
                "(no title)"
            } else {
                tab.title.as_str()
            };
            out.push_str(&format!(
                "  {}. {}{}\n     {}\n",
                tab_number + 1,
                title.replace('\n', " "),
                markers,
                tab.url
            ));
            if tab.history.len() > 1 {
                out.push_str(&format!(
                    "     history: {} back, {} forward\n",
                    tab.current,
                    tab.history.len() - 1 - tab.current
                ));
                for (position, entry) in tab.history.iter().enumerate() {
                    let mark = if position == tab.current { '>' } else { ' ' };
                    out.push_str(&format!(
                        "      {mark} {:>2}  {}\n",
                        position + 1,
                        entry.url
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339(1_796_510_096), "2026-12-05T22:34:56Z");
    }

    #[test]
    fn names() {
        for good in ["research", "a", "2026-12.v1_x"] {
            assert!(validate_name(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            ".hidden",
            "-x",
            "a/b",
            "../up",
            "space name",
            "é",
            &"x".repeat(65),
        ] {
            assert!(validate_name(bad).is_err(), "{bad}");
        }
    }
}
