//! Command-line interface for people and AI agents.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Args, Parser, Subcommand};
use serde_json::json;

use crate::{open, profile, session, snapshot};

#[derive(Parser)]
#[command(
    name = "firefox-tabs",
    version,
    about = "Save the open Firefox tabs with their back/forward history, and open them again",
    after_help = "Snapshots are stored in $FIREFOX_TABS_DIR, else $XDG_DATA_HOME/firefox-tabs, \
                  else ~/.local/share/firefox-tabs. Use --json for machine-readable output."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Args)]
struct Common {
    /// Snapshot directory (overrides FIREFOX_TABS_DIR and the default)
    #[arg(long, value_name = "DIR", global = true)]
    dir: Option<PathBuf>,
    /// Print one JSON document instead of text
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Save every open window and tab, with each tab's back/forward history
    Save {
        /// Label for the snapshot (letters, digits, '.', '_', '-')
        #[arg(long)]
        name: Option<String>,
        /// Firefox profile directory (default: found automatically)
        #[arg(long, value_name = "DIR")]
        profile: Option<PathBuf>,
        #[command(flatten)]
        common: Common,
    },
    /// List saved snapshots, oldest first
    List {
        #[command(flatten)]
        common: Common,
    },
    /// Show a snapshot: windows, tabs and history
    Show {
        /// `latest`, a snapshot name, file name or path
        #[arg(default_value = "latest")]
        snapshot: String,
        #[command(flatten)]
        common: Common,
    },
    /// Open the tabs of a snapshot in new Firefox windows (current page of each tab)
    Open {
        /// `latest`, a snapshot name, file name or path
        #[arg(default_value = "latest")]
        snapshot: String,
        /// Open only this saved window (numbered from 1, as in `show`)
        #[arg(long, value_name = "N")]
        window: Option<usize>,
        /// Report what would be opened without starting the browser
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        common: Common,
    },
}

fn snapshot_dir(common: &Common) -> Result<PathBuf, String> {
    match &common.dir {
        Some(dir) => Ok(dir.clone()),
        None => snapshot::default_dir(),
    }
}

fn print_json(value: &impl serde::Serialize) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn save(name: Option<String>, profile_dir: Option<PathBuf>, common: &Common) -> Result<(), String> {
    if let Some(name) = &name {
        snapshot::validate_name(name)?;
    }
    let dir = snapshot_dir(common)?;
    let profile_dir = match profile_dir {
        Some(dir) => dir,
        None => {
            let home = std::env::var_os("HOME").ok_or("HOME is not set; pass --profile")?;
            profile::find_default_profile(Path::new(&home))?
        }
    };
    let (windows, source) = session::read_profile_session(&profile_dir)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let snap = snapshot::new_snapshot(windows, name, &source, now);
    let path = snapshot::save(&dir, &snap)?;
    if common.json {
        print_json(&json!({
            "path": path,
            "saved_at": snap.saved_at,
            "name": snap.name,
            "windows": snap.windows.len(),
            "tabs": snap.tab_count(),
            "history_entries": snap.history_count(),
        }))
    } else {
        println!(
            "Saved {} windows, {} tabs ({} history entries) to {}",
            snap.windows.len(),
            snap.tab_count(),
            snap.history_count(),
            path.display()
        );
        Ok(())
    }
}

fn list(common: &Common) -> Result<(), String> {
    let dir = snapshot_dir(common)?;
    let (listed, warnings) = snapshot::list(&dir)?;
    for warning in &warnings {
        eprintln!("firefox-tabs: {warning}");
    }
    if common.json {
        return print_json(&listed);
    }
    if listed.is_empty() {
        println!("No snapshots in {}", dir.display());
    }
    for item in &listed {
        let name = item
            .name
            .as_deref()
            .map(|name| format!("  [{name}]"))
            .unwrap_or_default();
        println!(
            "{}  {} windows, {} tabs  {}{}",
            item.saved_at, item.windows, item.tabs, item.file, name
        );
    }
    Ok(())
}

fn show(selector: &str, common: &Common) -> Result<(), String> {
    let path = snapshot::resolve(&snapshot_dir(common)?, selector)?;
    let snap = snapshot::load(&path)?;
    if common.json {
        print_json(&snap)
    } else {
        print!("{}", snapshot::render_text(&snap));
        Ok(())
    }
}

fn open_tabs(
    selector: &str,
    window: Option<usize>,
    dry_run: bool,
    common: &Common,
) -> Result<(), String> {
    let path = snapshot::resolve(&snapshot_dir(common)?, selector)?;
    let snap = snapshot::load(&path)?;
    let plan = open::plan(&snap, &open::browser_command()?, window)?;
    if !dry_run {
        open::launch(&plan)?;
    }
    if common.json {
        return print_json(&json!({
            "snapshot": path,
            "dry_run": dry_run,
            "windows": plan.windows,
            "tabs": plan.tabs,
            "commands": plan.commands,
            "skipped": plan.skipped,
        }));
    }
    let verb = if dry_run { "Would open" } else { "Opened" };
    println!(
        "{verb} {} tabs in {} new windows from {}",
        plan.tabs,
        plan.windows,
        path.display()
    );
    for skipped in &plan.skipped {
        println!(
            "Skipped window {} tab {}: {} ({})",
            skipped.window, skipped.tab, skipped.url, skipped.reason
        );
    }
    Ok(())
}

/// Run the command line; returns the process exit status.
pub fn run(args: Vec<OsString>) -> i32 {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let _ = error.print();
            return error.exit_code();
        }
    };
    let result = match &cli.command {
        Commands::Save {
            name,
            profile,
            common,
        } => save(name.clone(), profile.clone(), common),
        Commands::List { common } => list(common),
        Commands::Show { snapshot, common } => show(snapshot, common),
        Commands::Open {
            snapshot,
            window,
            dry_run,
            common,
        } => open_tabs(snapshot, *window, *dry_run, common),
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("firefox-tabs: {error}");
            1
        }
    }
}
