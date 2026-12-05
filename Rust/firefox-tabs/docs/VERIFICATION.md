# Verification — first iteration (save, list, show, open)

Date: 2026-12-05. Ubuntu (X11 session), Rust 1.97.1, Firefox 161.0 (snap).
Dependencies are pinned by `Cargo.lock`; build artifacts stay outside Git.

## Automated evidence

`cargo test --locked`: **25 tests passed** (5 unit, 13 save acceptance,
7 open acceptance). They use synthetic sessions written in the mozlz4 format
and a fake browser that records its arguments; they never read a real profile
or start Firefox.

- Save story: windows, tabs, history order, current position, pinned and
  active tab exactly as expected; closed tabs, closed windows and frame entries
  absent; the profile tree byte-for-byte unchanged after `save`; snap, .deb and
  Flatpak roots; the most recently used installation wins; `[Install…]`
  default preferred and `--profile` override; newest session file read and the
  backup used when both primary files are damaged; clear errors with exit 1;
  mode 0600 files in a 0700 folder, never overwritten, no temporary files left;
  a missing parent folder is never created; invalid names rejected before any
  write; `FIREFOX_TABS_DIR`, `XDG_DATA_HOME` and the home default; `list`,
  `show` and `--json` output, including a warning for a foreign `.json` file.
- Reopen story: one new window per saved window with tabs in order; unsafe
  URLs (`javascript:`, `data:` in any case, option-like values) never reach the
  browser and are reported with window and tab numbers; every invocation is
  exactly one flag (`--new-window` or `--new-tab`) and one URL; `--window N`
  and its range check; `--dry-run`, `save`, `list` and `show` never launch the
  browser; a failing browser gives exit 1; a saved session round-trips into
  `open`.
- Mutation check: disabling the URL rejection made 5 tests fail; allowing a
  missing parent folder to be created made 1 test fail. Both were restored.

`cargo clippy --locked --all-targets -- -D warnings` and `cargo fmt --check`
pass. `pdd contracts check prompts/ --stories user_stories/` reports no
warnings or errors.

## Real Firefox evidence (manual, not repeated by the tests)

- `save` against a real running profile produced a snapshot of 2 windows,
  13 tabs and 73 history entries with correct back/forward positions. The
  snapshot is not committed.
- `open` was checked against a separate headless Firefox with a temporary
  profile, so no personal browser window was involved:
  - A single `--new-window A B C` call put A in one new window and B, C in
    another; `--new-window A --new-tab B --new-tab C` in one call sent B and C
    to an older window. These findings fixed the design of one call per tab.
  - With Firefox running, the implementation opened a two-window snapshot as
    two new windows with the right tabs in order, skipped a `javascript:` tab,
    and left the five existing windows unchanged.
  - With Firefox not running, the first call started Firefox and the remaining
    calls were handed to it: both windows were complete (about 16 seconds,
    mostly the wait for the newly started browser).

## Not yet verified

- `open` on the visible desktop Firefox. On a real desktop, `--new-tab` goes
  to the most recently focused window; if the window manager does not focus
  the new window, or the user clicks elsewhere during opening, later tabs may
  land in another window. This needs one check on the user's desktop with
  their approval.
- Flatpak and .deb Firefox are covered by synthetic layouts only.
- No provider-backed `pdd intent apply`, `pdd sync` or `pdd detect --stories`
  was run (see the intent record).
