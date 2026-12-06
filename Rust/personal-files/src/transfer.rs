//! Explicit file-copy operations and portable desktop clipboard payloads.
use gtk::{gio, glib, prelude::*};
use std::{
    collections::HashSet,
    ffi::OsString,
    fs, io,
    os::unix::fs::symlink,
    path::{Component, Path, PathBuf},
};

pub const FILES_TARGET: &str = "x-special/gnome-copied-files";
pub const URI_TARGET: &str = "text/uri-list";

fn valid_path(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && !path.components().any(|c| matches!(c, Component::ParentDir))
}

pub fn file_uris(paths: &[PathBuf]) -> Result<Vec<String>, String> {
    paths
        .iter()
        .map(|path| {
            if !valid_path(path) {
                return Err("Select local files or folders to copy".into());
            }
            glib::filename_to_uri(path, None)
                .map(|uri| uri.to_string())
                .map_err(|e| e.to_string())
        })
        .collect()
}

pub fn decode_clipboard(data: &[u8], gnome: bool) -> Result<Vec<PathBuf>, String> {
    if data.len() > 4 * 1024 * 1024 {
        return Err("Clipboard file selection is too large".into());
    }
    let text = std::str::from_utf8(data).map_err(|_| "Invalid file clipboard encoding")?;
    let mut lines = text.lines();
    if gnome && lines.next() != Some("copy") {
        return Err("Use Copy in the source application before pasting files here".into());
    }
    let mut paths = Vec::new();
    for uri in lines.filter(|s| !s.is_empty() && !s.starts_with('#')) {
        if !uri.starts_with("file://") || uri.chars().any(char::is_control) {
            return Err("Clipboard must contain copied local files".into());
        }
        let (path, host) = glib::filename_from_uri(uri).map_err(|e| e.to_string())?;
        if host
            .as_deref()
            .is_some_and(|h| !h.is_empty() && h != "localhost")
            || !valid_path(&path)
        {
            return Err("Clipboard must contain unambiguous local files or folders".into());
        }
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    if paths.is_empty() {
        return Err("No copied files on the clipboard".into());
    }
    Ok(paths)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collision {
    KeepBoth,
    Skip,
    Cancel,
}

#[derive(Debug, Default)]
pub struct CopyReport {
    pub copied: Vec<PathBuf>,
    pub skipped: usize,
    pub cancelled: bool,
    pub errors: Vec<String>,
}

enum CopyError {
    Exists,
    Failed(String),
}

fn io_error(e: io::Error) -> CopyError {
    if e.kind() == io::ErrorKind::AlreadyExists {
        CopyError::Exists
    } else {
        CopyError::Failed(e.to_string())
    }
}

fn node(source: &Path, target: &Path, cancel: &gio::Cancellable) -> Result<(), CopyError> {
    if cancel.is_cancelled() {
        return Err(CopyError::Failed("Copy cancelled".into()));
    }
    let metadata = fs::symlink_metadata(source).map_err(io_error)?;
    if metadata.file_type().is_symlink() {
        return symlink(fs::read_link(source).map_err(io_error)?, target).map_err(io_error);
    }
    if metadata.is_dir() {
        fs::create_dir(target).map_err(io_error)?;
        // Errors below this point leave a partial directory and MUST NOT be
        // mistaken for a top-level collision that could authorize another copy.
        let contents = || -> Result<(), String> {
            for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                node(&entry.path(), &target.join(entry.file_name()), cancel).map_err(
                    |e| match e {
                        CopyError::Exists => format!(
                            "{} already exists",
                            target.join(entry.file_name()).display()
                        ),
                        CopyError::Failed(error) => format!("{}: {error}", entry.path().display()),
                    },
                )?;
            }
            fs::set_permissions(target, metadata.permissions()).map_err(|e| e.to_string())
        };
        return contents().map_err(CopyError::Failed);
    }
    if !metadata.is_file() {
        return Err(CopyError::Failed(
            "Only regular files, folders and symbolic links can be copied".into(),
        ));
    }
    gio::File::for_path(source)
        .copy(
            &gio::File::for_path(target),
            gio::FileCopyFlags::NOFOLLOW_SYMLINKS,
            Some(cancel),
            None,
        )
        .map_err(|e| {
            if e.matches(gio::IOErrorEnum::Exists) {
                CopyError::Exists
            } else {
                CopyError::Failed(e.to_string())
            }
        })
}

fn duplicate_name(source: &Path, directory: bool, index: usize) -> OsString {
    let mut name = if directory {
        source.file_name()
    } else {
        source.file_stem()
    }
    .unwrap_or_default()
    .to_os_string();
    name.push(if index == 1 {
        " (copy)".to_string()
    } else {
        format!(" (copy {index})")
    });
    if !directory {
        if let Some(extension) = source.extension() {
            name.push(".");
            name.push(extension);
        }
    }
    name
}

/// Blocking: caller supplies conflict decisions without involving GTK here.
/// Existing files are never replaced. A failed/cancelled copy may leave a
/// partial destination, named in the report, while all sources remain intact.
pub fn copy_with(
    paths: &[PathBuf],
    destination: &Path,
    mut conflict: impl FnMut(&Path) -> Collision,
    cancel: &gio::Cancellable,
) -> CopyReport {
    let mut report = CopyReport::default();
    let dest = if destination.is_absolute() && destination.is_dir() {
        fs::canonicalize(destination)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Paste destination must be an existing absolute folder",
        ))
    };
    let dest = match dest {
        Ok(path) => path,
        Err(error) => {
            report.errors.push(error.to_string());
            return report;
        }
    };
    let mut seen = HashSet::new();
    for source in paths {
        if cancel.is_cancelled() {
            report.cancelled = true;
            break;
        }
        if !seen.insert(source) {
            continue;
        }
        let result = (|| -> Result<Option<PathBuf>, String> {
            if !valid_path(source) {
                return Err("Refusing a root, relative or ambiguous source".into());
            }
            let metadata = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
            if metadata.is_dir() {
                let canonical = fs::canonicalize(source).map_err(|e| e.to_string())?;
                if dest.starts_with(canonical) {
                    return Err("Cannot copy a folder into itself or its descendants".into());
                }
            }
            let original = destination.join(source.file_name().unwrap());
            let mut target = original.clone();
            let mut keep_both = false;
            let mut index = 0;
            loop {
                if cancel.is_cancelled() {
                    report.cancelled = true;
                    return Ok(None);
                }
                match node(source, &target, cancel) {
                    Ok(()) => return Ok(Some(target)),
                    Err(CopyError::Failed(error)) => {
                        return Err(format!(
                            "{}: {error}. The destination may be incomplete.",
                            target.display()
                        ))
                    }
                    Err(CopyError::Exists) => {
                        let decision = if keep_both {
                            Collision::KeepBoth
                        } else {
                            conflict(&target)
                        };
                        match decision {
                            Collision::Skip => {
                                report.skipped += 1;
                                return Ok(None);
                            }
                            Collision::Cancel => {
                                report.cancelled = true;
                                return Ok(None);
                            }
                            Collision::KeepBoth => {
                                keep_both = true;
                                index += 1;
                                target = destination.join(duplicate_name(
                                    source,
                                    metadata.is_dir(),
                                    index,
                                ));
                            }
                        }
                    }
                }
            }
        })();
        match result {
            Ok(Some(target)) => report.copied.push(target),
            Ok(None) => {}
            Err(error) => report.errors.push(format!("{}: {error}", source.display())),
        }
        if cancel.is_cancelled() {
            report.cancelled = true;
        }
        if report.cancelled {
            break;
        }
    }
    report
}
