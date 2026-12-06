use gtk::{gio, prelude::*};
use personal_files::transfer::{self, Collision};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
};
use tempfile::TempDir;

fn copy(
    paths: &[std::path::PathBuf],
    destination: &Path,
    decision: Collision,
) -> transfer::CopyReport {
    transfer::copy_with(paths, destination, |_| decision, &gio::Cancellable::new())
}

#[test]
fn mixed_group_copies_nested_contents_and_preserves_every_original_and_permissions() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let folder = root.join("folder Δ/nested");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(".hidden"), b"nested bytes\0").unwrap();
    let file = root.join("a b's $document.txt");
    fs::write(&file, "original").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let dest = root.join("destination");
    fs::create_dir(&dest).unwrap();
    let report = copy(
        &[file.clone(), root.join("folder Δ")],
        &dest,
        Collision::Cancel,
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.copied.len(), 2);
    assert_eq!(
        fs::read_to_string(dest.join(file.file_name().unwrap())).unwrap(),
        "original"
    );
    assert_eq!(
        fs::read(dest.join("folder Δ/nested/.hidden")).unwrap(),
        b"nested bytes\0"
    );
    assert_eq!(fs::read(folder.join(".hidden")).unwrap(), b"nested bytes\0");
    assert_eq!(
        fs::metadata(dest.join(file.file_name().unwrap()))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o640
    );
    fs::write(dest.join(file.file_name().unwrap()), "changed copy").unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), "original");
}

#[test]
fn links_are_copied_as_links_including_broken_and_recursive_links() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("source")).unwrap();
    fs::write(root.join("important"), "keep").unwrap();
    symlink("../important", root.join("source/link")).unwrap();
    symlink("absent", root.join("source/broken")).unwrap();
    symlink(".", root.join("source/loop")).unwrap();
    fs::create_dir(root.join("dest")).unwrap();
    let report = copy(
        &[root.join("source")],
        &root.join("dest"),
        Collision::Cancel,
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    for (name, target) in [
        ("link", "../important"),
        ("broken", "absent"),
        ("loop", "."),
    ] {
        assert_eq!(
            fs::read_link(root.join("dest/source").join(name)).unwrap(),
            Path::new(target)
        );
    }
    assert_eq!(fs::read_to_string(root.join("important")).unwrap(), "keep");
}

#[test]
fn name_conflicts_keep_both_with_extensions_and_never_merge_folders() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::write(root.join("notes.txt"), "source").unwrap();
    fs::create_dir_all(root.join("folder/sub")).unwrap();
    fs::write(root.join("folder/sub/data"), "nested").unwrap();
    let report = copy(
        &[root.join("notes.txt"), root.join("folder")],
        root,
        Collision::KeepBoth,
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        fs::read_to_string(root.join("notes (copy).txt")).unwrap(),
        "source"
    );
    assert_eq!(
        fs::read_to_string(root.join("folder (copy)/sub/data")).unwrap(),
        "nested"
    );
    let report = copy(&[root.join("notes.txt")], root, Collision::KeepBoth);
    assert_eq!(report.copied, vec![root.join("notes (copy 2).txt")]);
    assert_eq!(
        fs::read_to_string(root.join("notes.txt")).unwrap(),
        "source"
    );
}

#[test]
fn existing_destination_symlink_never_overwrites_its_target() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("dest")).unwrap();
    fs::write(root.join("document.txt"), "new contents").unwrap();
    fs::write(root.join("important"), "keep these contents").unwrap();
    symlink(root.join("important"), root.join("dest/document.txt")).unwrap();
    let report = copy(
        &[root.join("document.txt")],
        &root.join("dest"),
        Collision::KeepBoth,
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        fs::read_to_string(root.join("important")).unwrap(),
        "keep these contents"
    );
    assert!(fs::symlink_metadata(root.join("dest/document.txt"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        fs::read_to_string(root.join("dest/document (copy).txt")).unwrap(),
        "new contents"
    );
}

#[test]
fn unsupported_special_files_fail_without_opening_them_or_stopping_other_items() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let _listener = std::os::unix::net::UnixListener::bind(root.join("socket")).unwrap();
    fs::create_dir(root.join("dest")).unwrap();
    fs::write(root.join("file"), "regular file").unwrap();
    let report = copy(
        &[root.join("socket"), root.join("file")],
        &root.join("dest"),
        Collision::Cancel,
    );
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.copied, vec![root.join("dest/file")]);
    assert!(!root.join("dest/socket").exists());
    assert!(root.join("socket").exists());
}

#[test]
fn skip_and_cancel_preserve_existing_destinations_including_broken_links() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("dest")).unwrap();
    fs::write(root.join("item"), "source").unwrap();
    symlink("missing", root.join("dest/item")).unwrap();
    let report = copy(&[root.join("item")], &root.join("dest"), Collision::Skip);
    assert_eq!(report.skipped, 1);
    assert!(report.errors.is_empty());
    let report = copy(&[root.join("item")], &root.join("dest"), Collision::Cancel);
    assert!(report.cancelled);
    assert!(report.copied.is_empty());
    assert_eq!(
        fs::read_link(root.join("dest/item")).unwrap(),
        Path::new("missing")
    );
    assert_eq!(fs::read_to_string(root.join("item")).unwrap(), "source");
}

#[test]
fn directory_into_itself_descendant_or_alias_is_rejected_without_writes() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("source/child")).unwrap();
    symlink(root.join("source/child"), root.join("alias")).unwrap();
    for dest in [
        root.join("source"),
        root.join("source/child"),
        root.join("alias"),
    ] {
        let report = copy(&[root.join("source")], &dest, Collision::KeepBoth);
        assert_eq!(report.errors.len(), 1);
        assert!(report.copied.is_empty());
    }
    assert_eq!(fs::read_dir(root.join("source")).unwrap().count(), 1);
    assert_eq!(fs::read_dir(root.join("source/child")).unwrap().count(), 0);
}

#[test]
fn errors_are_per_item_other_items_finish_and_duplicates_are_deduplicated() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::write(root.join("good"), "keep").unwrap();
    fs::create_dir(root.join("dest")).unwrap();
    let report = copy(
        &[
            root.join("absent"),
            root.join("good"),
            root.join("good"),
            "/".into(),
            "relative".into(),
            root.join("../ambiguous"),
        ],
        &root.join("dest"),
        Collision::Cancel,
    );
    assert_eq!(report.copied, vec![root.join("dest/good")]);
    assert_eq!(report.errors.len(), 4);
    assert_eq!(fs::read_to_string(root.join("good")).unwrap(), "keep");
}

#[test]
fn destination_created_during_conflict_resolution_is_never_overwritten() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::write(root.join("notes.txt"), "original").unwrap();
    let report = transfer::copy_with(
        &[root.join("notes.txt")],
        root,
        |_| {
            fs::write(root.join("notes (copy).txt"), "other process").unwrap();
            Collision::KeepBoth
        },
        &gio::Cancellable::new(),
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        fs::read_to_string(root.join("notes (copy).txt")).unwrap(),
        "other process"
    );
    assert_eq!(
        fs::read_to_string(root.join("notes (copy 2).txt")).unwrap(),
        "original"
    );
}

#[test]
fn cancellation_and_invalid_destinations_do_not_start_copying() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::write(root.join("file"), "source").unwrap();
    fs::create_dir(root.join("dest")).unwrap();
    let cancel = gio::Cancellable::new();
    cancel.cancel();
    let report = transfer::copy_with(
        &[root.join("file")],
        &root.join("dest"),
        |_| panic!("cancelled"),
        &cancel,
    );
    assert!(report.cancelled);
    assert_eq!(fs::read_dir(root.join("dest")).unwrap().count(), 0);
    for dest in [root.join("absent"), root.join("file"), "relative".into()] {
        assert!(!copy(&[root.join("file")], &dest, Collision::Cancel)
            .errors
            .is_empty());
    }
}

#[test]
fn unreadable_files_and_partial_folders_report_errors_without_altering_sources() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("folder")).unwrap();
    fs::create_dir(root.join("dest")).unwrap();
    let source = root.join("folder/locked");
    fs::write(&source, "private").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o0)).unwrap();
    let report = copy(
        &[root.join("folder")],
        &root.join("dest"),
        Collision::Cancel,
    );
    fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(!report.errors.is_empty(), "permission failure must be real");
    assert!(report.copied.is_empty());
    assert_eq!(fs::read_to_string(source).unwrap(), "private");
}

#[test]
fn clipboard_roundtrips_escaped_local_paths_and_preserves_symlink_aliases() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let paths = vec![root.join("alias/a b's $Δ\nnotes.txt"), root.join("folder")];
    let uris = transfer::file_uris(&paths).unwrap();
    assert!(uris[0].contains("%20"));
    assert!(uris[0].contains("%0A"));
    assert_eq!(
        transfer::decode_clipboard(format!("copy\n{}", uris.join("\n")).as_bytes(), true).unwrap(),
        paths
    );
    assert_eq!(
        transfer::decode_clipboard(
            format!("# local files\r\n{}\r\n", uris.join("\r\n")).as_bytes(),
            false
        )
        .unwrap(),
        paths
    );
    assert!(
        !root.join("alias").exists(),
        "encoding/decoding must not touch files"
    );
}

#[test]
fn clipboard_rejects_plain_text_remote_malformed_and_cut_payloads() {
    for (text, gnome) in [
        ("/tmp/notes", false),
        ("https://example.com/file", false),
        ("file://remote.invalid/tmp/item", false),
        ("file:///tmp/bad%XX", false),
        ("file:///tmp/nul%00", false),
        ("cut\nfile:///tmp/item", true),
        ("copy\nfile:///", true),
        ("", false),
        ("file:///tmp/../bad", false),
    ] {
        assert!(
            transfer::decode_clipboard(text.as_bytes(), gnome).is_err(),
            "accepted {text:?}"
        );
    }
}
