# Personal Files

A native **Rust + GTK 3 application for Ubuntu**, inspired by Finder. Your
favorite, recent, and frequent directories are one click away. Hidden files
are always visible.

## Run

Open **Personal Files** from Ubuntu's application menu after installation, or:

```bash
~/.local/bin/personal-files
~/.local/bin/personal-files /path/to/a/folder
```

From this directory, `./launch.sh` runs the cached release build and builds it
if missing. `./install.sh` builds and installs it for the current user. Restart an already open Personal Files window after upgrading to use the new
version. The installer atomically replaces the executable, so running copies
can finish normally. No sudo
is needed for installation, and it does not replace Ubuntu's default Files app.

## Use

- **Ctrl+T** or **+** opens the current folder in a new tab. Right-click a folder
  or sidebar place for **Open in New Tab**. Each tab keeps its own folder,
  selection, sorting and back/forward history. **Ctrl+Tab / Ctrl+Shift+Tab**
  cycles tabs. **× / Ctrl+W** closes a tab, retaining at least one. Tab order,
  folders, sorting and the active tab restore on restart; runtime selections
  and back/forward history are not restored across restarts.
- Paste a path into the always-visible bar and press **Enter**. Absolute paths,
  `~/…`, and paths relative to the current folder work. A file path opens its
  parent and selects the file. **Ctrl+L** focuses the bar.
- Click **☆** or press **Ctrl+D** to pin/unpin the current folder. Right-click
  folders for **Add to Favorites**, or drag folders into the sidebar. Click a
  saved place to open it; hover to see its full path.
- **Recent** automatically remembers your latest seven places; **Frequent**
  shows five places ranked by visit count and recency. Both survive restart.
  Automatic history never silently changes your manual Favorites.
- Click **Name**, **Modified**, or **Size** to sort; click again to reverse.
  Folders remain first. Their size is shown as “—” rather than a recursive total.
- Select files/folders with **Ctrl-click** (separate items), **Shift-click**
  (a range), or **Ctrl+A** (all listed items). **Ctrl+C**, toolbar **Copy**, or
  right-click **Copy** copies the selection. Navigate to a destination in the
  same tab or switch tabs, then use **Ctrl+V**, toolbar **Paste**, or right-click
  **Paste** to copy the items there. Directories include their nested contents.
  Copy/paste exchanges local files with Ubuntu Files using the desktop clipboard.
  Originals are preserved, including symlinks. A name conflict offers **Keep
  Both**, **Skip**, or **Cancel**; Keep Both creates a name such as
  `notes (copy).txt`. Existing folders are never silently merged. Copying runs
  in the background; errors and partial results appear in a dialog. Closing the
  window cancels outstanding copying; completed or partial copies may remain.
  Cut/move and remote clipboard files are outside this feature.
- **Copy Full Path** and **Copy Shell-Quoted Path** remain in the right-click
  menu. **Ctrl+Shift+C** copies shell-quoted paths for a POSIX terminal.
  Background path-copy actions copy the current folder's path. Text copying,
  pasting and select-all within the path bar and Commands retain normal behavior.
- **Alt+Left/Right** goes back/forward; **Alt+Up** opens the parent.
  **Ctrl+R** or **F5** refreshes. Local folder changes also refresh automatically.
- Double-click or press **Enter** to open a folder/document. Documents use
  Ubuntu's registered default application.
- Right-click selected files or folders for **Move to Trash** or **Delete
  Permanently…**. Trash uses Ubuntu's recoverable Trash. Permanent deletion
  requires confirmation and defaults to Cancel. Multiple selections and nonempty
  folders work; deleting a symlink preserves its target. Operation errors appear
  in a dialog. Right-clicking empty space does not offer removal of the folder.
- Click **Commands** at the bottom, or press **Ctrl+`**, to show/hide a compact
  command area. Enter a short command and press **Enter** or **Run**. It runs
  in the active tab's displayed folder at submission time; output, errors and
  exit status appear below. **Stop** cancels the command and its ordinary child
  processes. Navigation remains available, and hiding the panel lets the command
  finish. Each submission starts a fresh `/bin/sh`; use `&&` or a pipeline to
  combine commands. This is a noninteractive runner with closed input, suitable
  for commands such as `pwd` or `git status`, rather than an interactive editor
  or password prompt. Output capture is bounded to 16 KiB per stream; commands
  and output are not saved in preferences. Closing the window stops a running
  command. The panel starts hidden.
- **Appearance** offers Silver, Midnight, Aurora and Automatic skins, plus a
  background image picker. Automatic uses file extensions, not document content:
  mostly pictures → Aurora; mostly code → Midnight; otherwise Silver.
- **Appearance → Clear Visit History** clears automatic places and keeps your
  explicit favorites. The shortcuts menu provides the keyboard reference.

State is local at `$XDG_CONFIG_HOME/personal-files/preferences.json` (normally
`~/.config/personal-files/preferences.json`). It contains visited paths, favorites,
sort and appearance settings; it is saved atomically with mode 0600. Invalid
state is backed up before recovery. No telemetry, content uploads, or background
network service. Browsing and favoriting do not rename, move or delete files.

## Build and verify

Requires Rust/Cargo and the Ubuntu GTK 3 runtime. A fresh build also needs:

```bash
sudo apt install libgtk-3-dev pkg-config build-essential
./build.sh
cargo test --locked
cargo test --locked desktop_story -- --ignored --nocapture
```

The last command needs a graphical display (or `xvfb-run`). Its fixture windows
and preferences are temporary. Ordinary `cargo test` intentionally ignores that
test; it must be run explicitly for desktop evidence. Set `PERSONAL_FILES_XDOTOOL` to an installed xdotool executable to also test
physical file-list selection and keyboard events on an isolated X11 display.
Set `PERSONAL_FILES_NAUTILUS_TEST=1` in a private D-Bus session on that display
to test an actual Ubuntu Files window in both directions (requires Nautilus
and xdotool). Do not enable these against an ordinary desktop session.
Physical pointer-driven drag interoperability is separate from the tested URI/drop handlers.

`build.sh` defaults build output to `~/.cache/personal-files/target` and respects
`CARGO_TARGET_DIR`. On the development machine it can also use GTK development
files extracted under `~/.cache/personal-files/gtk-dev`, without system package
installation. For direct Cargo commands on that machine, export:

```bash
export PKG_CONFIG_PATH="$HOME/.cache/personal-files/gtk-dev/usr/lib/$(gcc -print-multiarch)/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
export CARGO_TARGET_DIR="$HOME/.cache/personal-files/target"
```

## PDD

The approved stories are in `user_stories/`: personal places, tabs, Ubuntu
installation/discovery, Trash/permanent deletion, compact commands and file copy/paste. Versioned
`.prompt` files and `architecture.json` map the implementation. See
`docs/PRODUCT_INTENT.md` for decisions and `docs/VERIFICATION.md` for exact
verification scope and the interrupted automated PDD run. The initial Python
reference was used for porting and is not a maintained project or dependency.

This first iteration targets Ubuntu only. A macOS version is a separate project.
