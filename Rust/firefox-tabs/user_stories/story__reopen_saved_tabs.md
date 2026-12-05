<!-- pdd-story-prompts: prompts/open_rust.prompt, prompts/snapshot_rust.prompt, prompts/cli_rust.prompt -->
<!-- pdd-story-dev-units: prompts/open_rust.prompt, prompts/snapshot_rust.prompt, prompts/cli_rust.prompt -->

# Reopen my saved Firefox tabs

As a Firefox user on Linux, I want to tell a command or an AI agent "open up
my Firefox with these tabs", so that a saved set of tabs comes back without
disturbing what I already have open.

Source request: intent `save-and-reopen-firefox-tabs-with-per-tab-histor-37073988`
("... to be able to say hey open up my Firefox with these tabs").

## Acceptance

1. `firefox-tabs open` opens the latest snapshot; a snapshot name, file name
   or path selects another one.
2. Each saved window opens as a new Firefox window containing the page shown
   in each of its saved tabs, in the saved order. `--window N` opens only the
   N-th saved window.
3. Tabs that are already open MUST NOT be closed, replaced or reordered.
4. `javascript:` and `data:` URLs, and values that Firefox would read as a
   command-line option, MUST NOT be passed to the browser; they are skipped
   and reported.
5. `--dry-run` reports what would be opened and MUST NOT launch the browser.
   `--json` reports opened windows, opened tabs and skipped tabs for agents.
6. Back/forward history is not restored by `open` in this iteration; that is
   the approved second step.
