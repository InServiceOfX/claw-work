# Firefox Tabs

Save every open Firefox tab on Linux, each with its back/forward history, and
open the saved tabs again later. One command-line program for people and for AI
coding agents (Claude Code, Codex, Grok Build, pi); every command takes
`--json`.

```text
firefox-tabs save [--name NAME] [--profile DIR]   save all windows and tabs
firefox-tabs list                                list snapshots, oldest first
firefox-tabs show [SNAPSHOT]                     windows, tabs and history
firefox-tabs open [SNAPSHOT] [--window N] [--dry-run]
                                                 reopen tabs in new windows
```

`SNAPSHOT` is `latest` (the default), a snapshot name, a file name or a path.
All commands accept `--dir DIR` and `--json`.

## Install

```bash
cargo install --locked --path Rust/firefox-tabs
```

This puts `firefox-tabs` in `~/.cargo/bin`. Tested with Rust 1.97 on Ubuntu.

## What is saved

Firefox already records each tab's history in its session store
(`sessionstore-backups/recovery.jsonlz4` while it runs, `sessionstore.jsonlz4`
after it exits). `save` reads that file and never writes to the profile, so it
works with Firefox open or closed. A snapshot records, for every window in
order, every tab in order:

- the URL and title of the page shown, and whether the tab is pinned;
- the full back/forward list (`history`, oldest first) and the position of the
  page shown (`current`);
- the active tab of the window (`active_tab`).

Limits come from Firefox: at most 50 history entries per tab by default
(`browser.sessionhistory.max_entries`); private windows are never in the
session store; while Firefox runs, the store is rewritten about every 15
seconds.

The default profile is found for the snap, .deb/tarball and Flatpak Firefox
(the most recently used one if there are several); `--profile DIR` overrides.

## Where snapshots go

`--dir DIR`, else `$FIREFOX_TABS_DIR`, else `$XDG_DATA_HOME/firefox-tabs`, else
`~/.local/share/firefox-tabs`. Files are named `YYYYMMDDTHHMMSSZ[-NAME].json`,
are never overwritten and are readable only by you (mode 0600, folder 0700).
The folder itself is created when missing, but never a missing parent: an
unmounted drive gives an error rather than a new folder elsewhere. Snapshots
contain your browsing history; keep them out of Git.

## Opening

`open` opens each saved window as a new Firefox window with the page each tab
was showing, in order. Tabs already open are not touched. `javascript:` and
`data:` URLs, and anything that Firefox would read as a command-line option, are
skipped and reported. `--dry-run` shows the browser invocations without running
them. Set `FIREFOX_TABS_BROWSER` to use another command (for example
`flatpak run org.mozilla.firefox`).

Firefox applies `--new-window` only to the URL right after it, so each window is
opened with one `--new-window` call followed by one `--new-tab` call per further
tab. If you click into another Firefox window while a large window is being
opened, the remaining tabs may land in the window you clicked.

Reopening tabs *with* their back/forward history is the planned second step:
Firefox has no command-line option for it, so it will add the saved windows to
the session file while Firefox is closed.

## For AI agents

```bash
firefox-tabs save --name before-refactor --json
firefox-tabs list --json
firefox-tabs show before-refactor --json
firefox-tabs open before-refactor --dry-run --json
```

Errors go to stderr prefixed with `firefox-tabs:`; the exit status is 0 on
success, 1 on failure and 2 on a usage error.

## Development

PDD-managed: `docs/PRODUCT_INTENT.md` holds the approved behavior, `prompts/`
the module specifications, `user_stories/` the acceptance stories and
`docs/VERIFICATION.md` the evidence.

```bash
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --check
```

Tests use synthetic sessions and a fake browser; they never read a real
profile or start Firefox.
