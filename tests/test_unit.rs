//! Tests for pure functions: formatting, name sanitization, Range parsing, mount naming.

mod common;

use common::{config, mount_names, state_with};
use sharelan::fmt::{human, parse_size};
use sharelan::mounts::{
    build_mounts, can_upload_here, kind_of, remove_mount, safe_upload_name, unique_name,
};
use sharelan::server::parse_range;
use sharelan::server::RangeSpec;

#[test]
fn human_formats_sizes() {
    assert_eq!(human(0), "0 B");
    assert_eq!(human(999), "999 B");
    assert_eq!(human(1024), "1.0 KB");
    assert_eq!(human(1536), "1.5 KB");
    assert_eq!(human(1 << 20), "1.0 MB");
    assert_eq!(human(5 * (1 << 30)), "5.0 GB");
}

#[test]
fn parse_size_reads_suffixes() {
    assert_eq!(parse_size("500").unwrap(), 500);
    assert_eq!(parse_size("10K").unwrap(), 10 << 10);
    assert_eq!(parse_size("2M").unwrap(), 2 << 20);
    assert_eq!(parse_size("20G").unwrap(), 20 << 30);
    assert_eq!(
        parse_size("1.5G").unwrap(),
        (1.5 * (1u64 << 30) as f64) as u64
    );
    assert_eq!(parse_size(" 4 g ").unwrap(), 4 << 30);
}

#[test]
fn parse_size_rejects_garbage() {
    assert!(parse_size("a whole lot").is_err());
}

#[test]
fn safe_upload_name_strips_path_components() {
    assert_eq!(safe_upload_name("../../evil.sh"), "evil.sh");
    assert_eq!(safe_upload_name("foo/bar.txt"), "bar.txt");
    assert_eq!(safe_upload_name("..\\..\\win.exe"), "win.exe");
    assert_eq!(safe_upload_name("CON"), "_CON");
    assert_eq!(safe_upload_name("nul.txt"), "_nul.txt");
    assert_eq!(safe_upload_name("...."), "upload");
    assert_eq!(safe_upload_name(""), "upload");
    assert_eq!(safe_upload_name("  space  .txt"), "space .txt");
}

#[test]
fn safe_upload_name_strips_control_chars() {
    assert!(!safe_upload_name("a\u{0}b.txt").contains('\u{0}'));
    assert!(!safe_upload_name("a\nb.txt").contains('\n'));
}

#[test]
fn safe_upload_name_limits_length() {
    let result = safe_upload_name(&format!("{}.txt", "A".repeat(500)));
    let stem = result
        .split_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(&result);
    assert!(stem.chars().count() <= 200);
}

#[test]
fn safe_upload_name_avoids_part_collision() {
    assert!(!safe_upload_name("disguise.part").ends_with(".part"));
}

#[test]
fn parse_range_matches_the_documented_behaviour() {
    assert_eq!(
        parse_range(Some("bytes=0-99"), 1000),
        RangeSpec::Bytes(0, 99)
    );
    assert_eq!(
        parse_range(Some("bytes=500-"), 1000),
        RangeSpec::Bytes(500, 999)
    );
    assert_eq!(
        parse_range(Some("bytes=-100"), 1000),
        RangeSpec::Bytes(900, 999)
    );
    // clamped to the file size
    assert_eq!(
        parse_range(Some("bytes=0-99999"), 1000),
        RangeSpec::Bytes(0, 999)
    );
    // multi-range -> send in full
    assert_eq!(
        parse_range(Some("bytes=0-99,200-299"), 1000),
        RangeSpec::Full
    );
    assert_eq!(parse_range(Some("bytes=abc"), 1000), RangeSpec::Full);
    // past the end of the file
    assert_eq!(parse_range(Some("bytes=2000-"), 1000), RangeSpec::Unsat);
    assert_eq!(parse_range(None, 1000), RangeSpec::None);
    assert_eq!(parse_range(Some("goat=0-9"), 1000), RangeSpec::None);
}

#[test]
fn unique_name_differentiates_duplicate_basenames() {
    let taken = vec!["report.pdf".to_string()];
    assert_eq!(unique_name("report.pdf", &taken), "report (2).pdf");
    let taken = vec!["report.pdf".to_string(), "report (2).pdf".to_string()];
    assert_eq!(unique_name("report.pdf", &taken), "report (3).pdf");
}

#[test]
fn build_mounts_uses_basename_not_full_path() {
    let tree = common::Tree::new();
    let (mounts, bad) = build_mounts(&[
        tree.path("Documents").to_string_lossy().into_owned(),
        tree.path("clip.mp4").to_string_lossy().into_owned(),
    ]);
    assert!(bad.is_empty());
    let names: Vec<&str> = mounts.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec!["Documents", "clip.mp4"]);
    assert_eq!(mounts[1].1, tree.path("clip.mp4"));
}

#[test]
fn build_mounts_differentiates_duplicate_basenames() {
    let tree = common::Tree::new();
    let (mounts, _) = build_mounts(&[
        tree.path("Documents/notes.txt")
            .to_string_lossy()
            .into_owned(),
        tree.path("other/notes.txt").to_string_lossy().into_owned(),
    ]);
    let names: Vec<&str> = mounts.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec!["notes.txt", "notes (2).txt"]);
    // what matters is the contents aren't swapped
    assert_eq!(
        std::fs::read_to_string(&mounts[1].1).unwrap(),
        "other version"
    );
}

#[test]
fn build_mounts_reports_bad_paths() {
    let tree = common::Tree::new();
    let (mounts, bad) = build_mounts(&[tree.path("ghost").to_string_lossy().into_owned()]);
    assert!(mounts.is_empty());
    assert_eq!(bad.len(), 1);
    assert_eq!(bad[0].1, "not found");
}

#[test]
fn kind_of_labels_files() {
    assert_eq!(kind_of("a.jpg", false), "image");
    assert_eq!(kind_of("a.MP4", false), "video");
    assert_eq!(kind_of("a.mp3", false), "audio");
    assert_eq!(kind_of("a.zip", false), "archive");
    assert_eq!(kind_of("a.pdf", false), "doc");
    assert_eq!(kind_of("a.py", false), "code");
    assert_eq!(kind_of("a.xyz", false), "file");
    assert_eq!(kind_of("a.xyz", true), "dir");
}

#[test]
fn no_args_shares_nothing() {
    // Running with no args is safe: the server starts but zero files are open. The
    // dangerous alternative would be silently defaulting to the current folder.
    let state = state_with(Vec::new());
    assert!(mount_names(&state).is_empty());
    assert_eq!(state.read(|inner| inner.initial_path.clone()), "");
}

#[test]
fn add_and_remove_path_while_running() {
    let tree = common::Tree::new();
    let state = state_with(Vec::new());
    let revision = state.read(|inner| inner.revision);

    let clip = tree.path("clip.mp4").to_string_lossy().into_owned();
    let (added, _skipped, _bad) = sharelan::mounts::add_paths(&state, std::slice::from_ref(&clip));
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].0, "clip.mp4");
    assert!(state.read(|inner| inner.revision > revision)); // polling clients use this

    // the same path isn't added twice
    let (_, skipped, _) = sharelan::mounts::add_paths(&state, std::slice::from_ref(&clip));
    assert_eq!(skipped, vec![clip]);
    assert_eq!(mount_names(&state).len(), 1);

    // a bad path is reported, not a reason to bring the server down
    let (_, _, bad) = sharelan::mounts::add_paths(
        &state,
        &[tree.path("ghost.txt").to_string_lossy().into_owned()],
    );
    assert_eq!(bad[0].1, "not found");

    assert_eq!(
        remove_mount(&state, "clip.mp4").as_deref(),
        Some("clip.mp4")
    );
    assert!(mount_names(&state).is_empty());
}

#[test]
fn remove_by_index() {
    let tree = common::Tree::new();
    let state = state_with(vec![
        tree.path("Documents").to_string_lossy().into_owned(),
        tree.path("clip.mp4").to_string_lossy().into_owned(),
    ]);
    assert_eq!(remove_mount(&state, "2").as_deref(), Some("clip.mp4"));
    assert_eq!(mount_names(&state), vec!["Documents"]);
}

#[test]
fn can_upload_here_follows_the_target() {
    // There's no global upload folder: whether upload is allowed is decided per-folder
    // (from the resolved target), not by a global flag.
    let tree = common::Tree::new();
    let state = state_with(vec![
        tree.path("clip.mp4").to_string_lossy().into_owned(),
        tree.path("other").to_string_lossy().into_owned(),
    ]);
    let clip = sharelan::mounts::resolve(&state, "clip.mp4").unwrap();
    let other = sharelan::mounts::resolve(&state, "other").unwrap();
    // a mount that's just a file -> not a folder -> can't upload there
    assert!(!can_upload_here(&state, clip.as_deref()));
    // a writable folder -> upload allowed
    assert!(can_upload_here(&state, other.as_deref()));
    // virtual root (multiple mounts) -> no target folder -> upload not allowed
    assert!(!can_upload_here(&state, None));
}

#[test]
fn read_only_mode_blocks_uploads() {
    let tree = common::Tree::new();
    let mut cfg = config(vec![tree.path("other").to_string_lossy().into_owned()]);
    cfg.read_only = true;
    let state = sharelan::configure(cfg).unwrap();
    let other = sharelan::mounts::resolve(&state, "other").unwrap();
    assert!(!can_upload_here(&state, other.as_deref()));
}

#[test]
fn explicit_dot_still_allowed() {
    let tree = common::Tree::new();
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(tree.dir.path()).unwrap();
    let (mounts, bad) = build_mounts(&[".".to_string()]);
    std::env::set_current_dir(previous).unwrap();
    assert!(bad.is_empty());
    assert_eq!(mounts.len(), 1);
}
