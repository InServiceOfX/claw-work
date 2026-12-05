# Product Intent — Firefox Tabs

Status: first iteration approved on 2026-12-05 (intent
`save-and-reopen-firefox-tabs-with-per-tab-histor-37073988`), implemented in
**Rust** for Ubuntu and similar Linux distributions.

## User outcome

The user keeps many tabs open in Firefox and wants, on command, to save them
and to open them again later. The command must be usable directly in a
terminal and by AI coding agents and harnesses (Claude Code, Codex, Grok
Build, pi), so every command also has a machine-readable form.

For each tab the user also wants its history: the pages that the Back button
would return to, back to the oldest one Firefox remembers, together with any
pages ahead of the current one (Forward).

## Approved behavior (first iteration)

One command-line program, `firefox-tabs`, with four commands:

- `save [--name NAME]` writes a snapshot of every open window and tab.
- `list` lists saved snapshots.
- `show [SNAPSHOT]` prints a snapshot as readable text.
- `open [SNAPSHOT] [--window N] [--dry-run]` opens the saved tabs again.

Every command accepts `--json` for agents. `SNAPSHOT` defaults to the latest
snapshot and may be a snapshot name, a snapshot file name or a path.

Rules:

- R1 (MUST): `save` records every tab of every open window: the URL and title
  of the page shown, the complete back/forward list that Firefox keeps, in
  order, with the position of the page shown, the window order, the active tab
  of each window and whether a tab is pinned.
- R2 (MUST): `save` only reads the Firefox profile. It works whether Firefox
  is running or closed.
- R3 (MUST): the default profile is found for the snap, the .deb/tarball and
  the Flatpak installations of Firefox; `--profile DIR` overrides it.
- R4 (MUST / MUST NOT): `open` opens each saved window as a new Firefox
  window with the page shown in each saved tab. It MUST NOT close, replace or
  reorder tabs that are already open.
- R5 (MUST NOT): `open` never passes `javascript:` or `data:` URLs, or a value
  that Firefox would read as a command-line option, to the browser. Such tabs
  are skipped and reported.
- R6: snapshots are stored in `$FIREFOX_TABS_DIR`, else
  `$XDG_DATA_HOME/firefox-tabs`, else `~/.local/share/firefox-tabs`;
  `--dir DIR` overrides all of these. Saved URLs are private: snapshot files
  are readable only by the user, and real URLs MUST NOT be committed to this
  repository (tests use synthetic sessions only).

## Facts that bound the behavior

- Firefox keeps at most `browser.sessionhistory.max_entries` (50 by default)
  history entries per tab, so "back to the beginning" means back to the oldest
  entry Firefox still has.
- Private windows are not written to the session store, so they cannot be
  saved.
- While Firefox runs, its session store is rewritten about every 15 seconds; a
  snapshot reflects the latest write.

## Second step (approved order, not yet built)

Reopen saved tabs *with* their back/forward history. Firefox has no
command-line option that loads a history list into a tab. The intended method:
while Firefox is closed, add the saved windows to the profile's session file
and have Firefox restore them at its next start. This step comes after save
and open work.

## Out of scope

Browsers other than Firefox; macOS and Windows; scheduled or automatic
snapshots (the human removed the earlier weekly snapshot on 2026-12-05).

## Intent history

- `docs/intents/intent__save-and-reopen-firefox-tabs-with-per-tab-histor-37073988.md`
  — initial request and approved meaning.
