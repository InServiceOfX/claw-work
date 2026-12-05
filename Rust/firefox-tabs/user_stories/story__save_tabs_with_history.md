<!-- pdd-story-prompts: prompts/profile_rust.prompt, prompts/session_rust.prompt, prompts/snapshot_rust.prompt, prompts/cli_rust.prompt -->
<!-- pdd-story-dev-units: prompts/profile_rust.prompt, prompts/session_rust.prompt, prompts/snapshot_rust.prompt, prompts/cli_rust.prompt -->

# Save my Firefox tabs with their history

As a Firefox user on Linux, I want one command, run by me or by an AI agent,
that saves every open tab together with its Back/Forward history, so that I
can see or restore my browsing state later.

Source request: intent `save-and-reopen-firefox-tabs-with-per-tab-histor-37073988`
("... save all my Firefox tabs (just Firefox browser for now) URLs and the
corresponding "history" of URLS visited in each of those tabs").

## Acceptance

1. With Firefox running or closed, `firefox-tabs save` writes one new snapshot
   containing every open window in order and every tab in order. Each tab has
   the URL and title of the page shown, the full back/forward list Firefox
   keeps (oldest first), the position of the page shown in that list, and
   whether it is pinned. Each window records its active tab.
2. Recently closed tabs and windows are not saved as open tabs.
3. The default profile is found for snap, .deb/tarball and Flatpak Firefox;
   `--profile DIR` selects another profile.
4. Saving MUST NOT change any file in the Firefox profile.
5. `--name NAME` labels the snapshot; `list`, `show` and `--json` let a person
   or an agent find it again and read every saved URL and history entry.
6. Snapshot files are readable only by the user. Saving MUST NOT create a
   missing parent directory of the snapshot folder (an unmounted drive must
   produce an error, not a new folder elsewhere).
7. A missing profile, missing session file or damaged session file produces a
   clear error and a nonzero exit status; a damaged newest file falls back to
   Firefox's own backup copy when one is readable.
