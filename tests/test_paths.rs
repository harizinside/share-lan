//! Path security tests: nothing a recipient sends should ever escape a mount.

mod common;

use common::{state_with, Tree};
use sharelan::mounts::{list_entries, resolve, ResolveErr};
use sharelan::state::AppState;

fn mounted(tree: &Tree) -> (std::sync::Arc<AppState>, String) {
    let state = state_with(vec![
        tree.path("Documents").to_string_lossy().into_owned(),
        tree.path("clip.mp4").to_string_lossy().into_owned(),
    ]);
    (state, "Documents".to_string())
}

#[test]
fn rejects_path_outside_mount() {
    let tree = Tree::new();
    let (state, _) = mounted(&tree);
    for p in [
        "Documents/../../etc/passwd",
        "Documents/../../../../../../etc/passwd",
        "Documents/..",
        "Documents/archive/../../..",
        "Documents/./../..",
    ] {
        assert!(
            matches!(resolve(&state, p), Err(ResolveErr::Denied)),
            "{p} should be denied"
        );
    }
}

#[cfg(windows)]
#[test]
fn rejects_windows_drive_paths() {
    let tree = Tree::new();
    let (state, _) = mounted(&tree);
    for p in ["Documents/C:/Windows", "Documents/C:\\Windows"] {
        assert!(
            matches!(resolve(&state, p), Err(ResolveErr::Denied)),
            "{p} should be denied"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_colon_in_a_file_name_is_fine_outside_windows() {
    let tree = Tree::new();
    std::fs::write(tree.path("Documents/a: note.txt"), "x").unwrap();
    let (state, _) = mounted(&tree);
    assert!(resolve(&state, "Documents/a: note.txt").is_ok());
}

#[test]
fn unknown_mount_is_missing() {
    let tree = Tree::new();
    let (state, _) = mounted(&tree);
    for p in ["/etc/passwd", "ghost", "ghost/whatever", "etc"] {
        assert!(
            matches!(resolve(&state, p), Err(ResolveErr::Missing)),
            "{p} should be missing"
        );
    }
}

#[cfg(unix)]
#[test]
fn symlink_pointing_outside_is_rejected() {
    let tree = Tree::new();
    let (state, _) = mounted(&tree);
    let link = tree.path("Documents/escape");
    std::os::unix::fs::symlink("/etc", &link).unwrap();
    assert!(matches!(
        resolve(&state, "Documents/escape/passwd"),
        Err(ResolveErr::Denied)
    ));
}

#[test]
fn normal_path_still_works() {
    let tree = Tree::new();
    let (state, _) = mounted(&tree);
    assert_eq!(resolve(&state, "").unwrap(), None); // virtual root = the mount list
    assert_eq!(
        resolve(&state, "Documents").unwrap(),
        Some(tree.path("Documents"))
    );
    assert_eq!(
        resolve(&state, "Documents/archive/coffee \u{2615}.txt").unwrap(),
        Some(tree.path("Documents/archive/coffee \u{2615}.txt"))
    );
    assert_eq!(
        resolve(&state, "/Documents/").unwrap(),
        Some(tree.path("Documents"))
    );
}

#[test]
fn dotfiles_are_hidden_by_default() {
    let tree = Tree::new();
    let (state, _) = mounted(&tree);
    let target = resolve(&state, "Documents").unwrap();
    let entries = list_entries(&state, "Documents", target.as_deref()).unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(!names.contains(&".secret"));
    assert!(names.contains(&"notes.txt"));
}

#[test]
fn hidden_can_be_enabled() {
    let tree = Tree::new();
    let mut cfg = common::config(vec![
        tree.path("Documents").to_string_lossy().into_owned(),
        tree.path("clip.mp4").to_string_lossy().into_owned(),
    ]);
    cfg.hidden = true;
    let state = sharelan::configure(cfg).unwrap();
    let target = resolve(&state, "Documents").unwrap();
    let entries = list_entries(&state, "Documents", target.as_deref()).unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&".secret"));
}

#[test]
fn listing_puts_folders_before_files() {
    let tree = Tree::new();
    let (state, _) = mounted(&tree);
    let target = resolve(&state, "Documents").unwrap();
    let entries = list_entries(&state, "Documents", target.as_deref()).unwrap();
    let kinds: Vec<bool> = entries.iter().map(|e| e.dir).collect();
    let mut sorted = kinds.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(kinds, sorted);
}

#[test]
fn part_files_are_excluded_from_the_listing() {
    let tree = Tree::new();
    let (state, _) = mounted(&tree);
    std::fs::write(tree.path("Documents/in-progress.part"), "not finished yet").unwrap();
    let target = resolve(&state, "Documents").unwrap();
    let entries = list_entries(&state, "Documents", target.as_deref()).unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(!names.contains(&"in-progress.part"));
}
