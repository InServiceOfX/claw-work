# Product Intent — Personal Files

Status: approved first iteration, implemented in **Rust + GTK 3 for Ubuntu**.
Meaning can evolve through ordinary feedback; maintain requirements, prompts,
story and acceptance checks together.

## User outcome

The user wants familiar directories available immediately instead of repeatedly
clicking through a deep or hidden directory hierarchy. For example,
`~/Documents/Physics` should
become directly available after visiting it, and also be manually pinnable.

## Approved behavior

An always-visible path field accepts absolute, home-relative and current-folder
relative paths. Hidden files are visible by default. A Finder-inspired list
has Name, Modified and Size sorting and a sidebar of explicit Favorites plus
automatic Recent/Frequent places. All survive restarting. Pin by star,
right-click, or folder drag. Copy plain full paths or separately shell-quoted
paths to the desktop clipboard. Use default Ubuntu applications for documents.
Provide normal back/forward/parent navigation, keyboard shortcuts, local folder
monitoring, readable errors and selectable skins/backgrounds.

Recent/Frequent is the automatic “queue”; it does not silently modify manual
Favorites. Save the latest 200 distinct visited directories; show seven Recent
and five Frequent, ranked by recency and by count/recency respectively. Refresh
does not count as a visit. Preserve unavailable favorites for removable mounts.
Store local preferences privately and atomically. Do not alter source files as
a side effect of browsing, copying paths or favoriting.

Skins: Silver, Midnight, Aurora, Automatic. Automatic uses a majority of file
extensions as an explainable first version, with Silver for mixed/empty folders.
It does not inspect document contents or infer private topics. A user-selected
local background image is supported and persists. Images stay outside Git.

## Boundaries and choices

- Ubuntu native desktop only. The human explicitly deferred macOS to another
  computer/project.
- Rust is authoritative. The human corrected the initially proposed Python
  technology after approving the behavior, and requested removal/sunsetting of
  Python after Rust parity. Rust passes the acceptance checks; Python is retired.
- General new-file creation, rename, move, thumbnails and recursive folder sizes
  remain outside this iteration. Clipboard copying was approved on 2026-11-18. Explicit Trash/permanent deletion and short
  command execution were approved on 2026-11-08; see the current additions below.
- No telemetry, network content processing, or automatic OS-default replacement.
- Existing unrelated repository files must be preserved; feature branch only.

## Request provenance

The original request captured by `pdd intent apply` is retained in redacted form under
`docs/intents/intent__ubuntu-finder-places-0eb63386.md`.
Personal absolute paths from that request are not republished. The record
keeps the historical Python scope/technology before the correction.
`docs/intents/rust-correction.md` preserves the later explicit Rust request and
approval to iterate. It supersedes technology and scope, not the accepted user
behavior. The original event is not rewritten to pretend Rust was chosen first.

The automated PDD architecture run was interrupted during step 2/19. This agent
then maintained the prompt graph, story, code and behavioral evidence directly.
No successful automated intent-apply/sync or generated contract is claimed.

<!-- pdd-intent-entry:can-we-also-be-able-to-open-tabs-in-the-personal-cdc1a062:start -->
## Can we also be able to "open tabs" in the Personal Files application?

- Intent event: [`docs/intents/intent__can-we-also-be-able-to-open-tabs-in-the-personal-cdc1a062.md`](intents/intent__can-we-also-be-able-to-open-tabs-in-the-personal-cdc1a062.md)
- Change kind: `add`
- Supersedes: none
- Scope: `existing_pdd_subproject_change`
- Technology: `not stated`

> Can we also be able to "open tabs" in the Personal Files application?
<!-- pdd-intent-entry:can-we-also-be-able-to-open-tabs-in-the-personal-cdc1a062:end -->

## Approved tabs behavior — 2026-10-16

Ctrl+T and the plus button duplicate the current folder in a new foreground
tab. Folder and saved-place context menus offer Open in New Tab. Each tab keeps
its folder, selection, sorting and back/forward history while the app runs.
Favorites and visit history remain shared. Ctrl+Tab/Ctrl+Shift+Tab cycle with
wrap; ×/Ctrl+W close a tab while retaining at least one. Background scan results
must not overwrite another tab, and switching must not count as a visit.

Restart restores tab order, folder paths, per-tab sorting and active tab.
Selections and back/forward stacks are runtime state, not persisted. Missing
saved folders fall back to Home in their own tab. Old preferences migrate by
opening the previous last folder with favorites and visit history preserved.
An explicit CLI PATH starts that requested folder rather than restoring the
previous session. See user_stories/story__tabs.md and docs/intents/tabs-approval.md.

The tabs `intent apply` captured its event but failed incremental architecture
because no model provider was configured. Prompts, story and Rust changes were
maintained directly; automated apply/sync/semantic detection is not claimed.

<!-- pdd-intent-entry:hi-for-personal-files-in-8ca1da20:start -->
## Hi, for personal files in...

- Intent event: [`docs/intents/intent__hi-for-personal-files-in-8ca1da20.md`](intents/intent__hi-for-personal-files-in-8ca1da20.md)
- Change kind: `add`
- Supersedes: none
- Scope: `existing_pdd_subproject_change`
- Technology: `not stated`

> Hi, for personal files in <repository-root>
> <local-shell>:<repository-root> make sure it was rebuilt with the code from this repo, and rebuilt for here locally Ubunut Linux so that it's a application I can find from Applications folder AND when I search for it after pressing the "Super" button, I can find it. and after verifying that, please, if you can when I right click on a file or folder there, allow for option to send to trash or delete, just like the Finder in Mac OS or in Ubunut Linux the Files application. Make those 2 a user story please. And then as a user, I find myself once I'm on a directory to need to have to do at most 1 or 2 small terminal command line commands, maybe show in 2 or 3 lines, very small at the bottom a place to run commands please and i can run them. and make it be toggle, I can toggle showing it or not please
<!-- pdd-intent-entry:hi-for-personal-files-in-8ca1da20:end -->

## Approved local desktop improvements — 2026-11-08

The user approved three stories in conversation ("approve please"): rebuild
from this subproject and verify Ubuntu Applications/search discovery; explicit
right-click Move to Trash or separately confirmed permanent deletion; and an
initially hidden, toggleable compact bottom command area running short commands
in the active folder with output/status. Deletion must preserve symlink targets,
never convert a trash failure into permanent deletion, and surface partial
failures. Commands must not block browsing or run on navigation/toggling.
The runner closes stdin and is not a full interactive terminal.

The exact approved PDD intake was attempted with local-only routing. It captured
the event but failed at the local model request, with no provider fallback.
Prompts, independent stories and implementation are maintained directly.
Automated sync and generated contracts are not claimed.

<!-- pdd-intent-entry:as-a-user-of-personal-files-in-claw-work-9ce006e9:start -->
## As a user of Personal Files in claw-work,...

- Intent event: [`docs/intents/intent__as-a-user-of-personal-files-in-claw-work-9ce006e9.md`](intents/intent__as-a-user-of-personal-files-in-claw-work-9ce006e9.md)
- Change kind: `add`
- Supersedes: none
- Scope: `existing_pdd_subproject_change`
- Technology: `rust`

> As a user of Personal Files in claw-work, <personal-files-project> the Ubuntu Linux version I want to be able to copy and paste individual files, "groups" of files that are highlighted and selected, and directory or selected directories, copy and paste them into another folder whether in another tab, or same tab but different directory that i navigate to, etc. I want to be able to do it with the "conventioanl" key board shortcuts of ubuntu linux, a "right click" drop down menu attached to my cursor just like any other Ubuntu Linux Files application GUI.
<!-- pdd-intent-entry:as-a-user-of-personal-files-in-claw-work-9ce006e9:end -->

## Approved copy and paste — 2026-11-18

Copy selected files, mixed groups and directories using Ctrl+C, toolbar Copy
and pointer-attached context menus. Ctrl+V and Paste copy into the displayed
folder after navigating or switching tabs. Ctrl/Shift selection and Ctrl+A work.
Exchange copied local files with Ubuntu Files. Retain explicit path-copy
commands and normal text editing. Copy recursively on a worker, preserving
originals and symlinks. Conflicts offer Keep Both, Skip or Cancel without
replacement or merging. Report errors/partial results; keep navigation usable.
See user_stories/story__copy_paste.md and prompts/transfer_rust.prompt.

Approved in conversation. PDD apply recorded this intent but failed its local
model architecture request without provider fallback. Prompt graph, independent
story, implementation and behavioral evidence are maintained directly.
