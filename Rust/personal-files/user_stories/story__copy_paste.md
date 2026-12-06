# Copy and paste selected files and folders

As a Personal Files user on Ubuntu, I want to copy individual files, highlighted groups of files, and one or several directories into another folder using familiar keyboard shortcuts or a right-click menu at my cursor, including after switching tabs or navigating within the same tab.

<!-- pdd-story-prompts: prompts/ui_rust.prompt, prompts/transfer_rust.prompt -->

## Acceptance

- Ctrl-click selects separate items, Shift-click selects a range and Ctrl+A selects all listed items. Right-clicking an already selected item retains the highlighted group.
- Ctrl+C, toolbar Copy and right-click Copy place the selected files/folders on the desktop clipboard. Ctrl+V and Paste in the destination's context menu copy them into the displayed folder; changing tabs or directories does not lose the copied selection.
- For example, copy two documents and a folder with nested contents in tab one, switch to tab two, and paste: all contents appear there while every original remains unchanged. The same works after navigating in the original tab.
- File copying interoperates with Ubuntu Files in both directions. Paths with spaces, quotes, Unicode and symlink aliases work.
- Name conflicts offer Keep Both, Skip and Cancel. Neither existing files nor directories are silently replaced or merged. Copying within the source folder supports Keep Both.
- Errors and partial results are visible. Invalid sources and attempts to copy a directory inside itself do not damage existing files. Navigation stays responsive during copying.
- Explicit plain and shell-quoted path-copy actions remain available. Text entries retain normal copy, paste and select-all behavior.

Meaning approved in conversation on 2026-11-18. This authored story is independent acceptance intent; no generated contract or successful automated PDD sync is claimed.
