//! ZIP tests: the byte layout must be exact, and chunked reads must line up seamlessly.
//! This is what makes ZIP resumable, so it's tested in the most detail here.

mod common;

use std::io::{Read, Seek, SeekFrom};

use common::{state_with, Tree};
use sharelan::mounts::walk_files;
use sharelan::state::AppState;
use sharelan::ziputil::{build_zip_plan, plan_steps, Step, ZipPlan};

/// Turn the planned steps back into bytes - the same bytes the server streams.
fn emit(plan: &ZipPlan, lo: u64, hi: u64) -> Vec<u8> {
    let mut out = Vec::new();
    for step in plan_steps(plan, lo, hi) {
        match step {
            Step::Bytes(bytes) => out.extend_from_slice(&bytes),
            Step::File {
                path,
                offset,
                length,
                ..
            } => {
                let mut file = std::fs::File::open(&path).unwrap();
                file.seek(SeekFrom::Start(offset)).unwrap();
                let mut buffer = vec![0u8; length as usize];
                file.read_exact(&mut buffer).unwrap();
                out.extend_from_slice(&buffer);
            }
        }
    }
    out
}

fn plan_for(state: &AppState, tree: &Tree) -> (ZipPlan, Vec<(std::path::PathBuf, String)>) {
    let files = walk_files(state, &tree.path("Documents"), "");
    let plan = build_zip_plan(state, &files).unwrap();
    (plan, files)
}

#[test]
fn computed_size_matches_bytes_emitted() {
    let tree = Tree::new();
    let state = state_with(Vec::new());
    let (plan, _) = plan_for(&state, &tree);
    assert_eq!(emit(&plan, 0, plan.total).len() as u64, plan.total);
}

#[test]
fn zip_is_valid_and_contents_correct() {
    let tree = Tree::new();
    let state = state_with(Vec::new());
    let (plan, _) = plan_for(&state, &tree);
    let bytes = emit(&plan, 0, plan.total);

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut names: Vec<String> = archive.file_names().map(|n| n.to_string()).collect();
    names.sort();
    assert_eq!(
        names,
        vec!["archive/coffee \u{2615}.txt", "data.bin", "notes.txt"]
    );
    let mut content = String::new();
    archive
        .by_name("archive/coffee \u{2615}.txt")
        .unwrap()
        .read_to_string(&mut content)
        .unwrap();
    assert_eq!(content, "unicode ok");
}

#[test]
fn dotfiles_are_excluded_from_the_zip() {
    let tree = Tree::new();
    let state = state_with(Vec::new());
    let (plan, _) = plan_for(&state, &tree);
    let bytes = emit(&plan, 0, plan.total);
    let archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    for name in archive.file_names() {
        assert!(!name.starts_with('.'), "{name} should not be in the zip");
        assert!(!name.contains("/."), "{name} should not be in the zip");
    }
}

#[test]
fn chunked_output_is_identical() {
    // The core of the resume feature: fetching in chunks must exactly match one big fetch.
    let tree = Tree::new();
    let state = state_with(Vec::new());
    let (plan, _) = plan_for(&state, &tree);
    let whole = emit(&plan, 0, plan.total);
    for step in [1u64, 7, 999, 4096, 65536] {
        let mut joined = Vec::new();
        let mut lo = 0;
        while lo < plan.total {
            let hi = (lo + step).min(plan.total);
            joined.extend_from_slice(&emit(&plan, lo, hi));
            lo = hi;
        }
        assert_eq!(joined, whole, "chunk size {step}");
    }
}

#[test]
fn resume_from_the_middle() {
    let tree = Tree::new();
    let state = state_with(Vec::new());
    let (plan, _) = plan_for(&state, &tree);
    let whole = emit(&plan, 0, plan.total);
    let middle = plan.total / 3;
    assert_eq!(
        emit(&plan, middle, plan.total),
        whole[middle as usize..].to_vec()
    );
}

#[test]
fn plan_is_stable_across_calls() {
    // Calling it twice must give identical bytes - otherwise resume would produce corruption.
    let tree = Tree::new();
    let state = state_with(Vec::new());
    let (plan, files) = plan_for(&state, &tree);
    let plan2 = build_zip_plan(&state, &files).unwrap();
    assert_eq!(plan2.total, plan.total);
    assert_eq!(emit(&plan2, 0, plan2.total), emit(&plan, 0, plan.total));
}

#[test]
fn crc_is_cached() {
    let tree = Tree::new();
    let state = state_with(Vec::new());
    let path = tree.path("Documents/data.bin");
    let first = sharelan::thumb::crc32_of(&state, &path).unwrap();
    let second = sharelan::thumb::crc32_of(&state, &path).unwrap();
    assert_eq!(first, second);
    assert_eq!(state.caches.crc.lock().unwrap().len(), 1);
}

#[test]
fn zip_of_all_mounts_is_prefixed_by_the_mount_name() {
    let tree = Tree::new();
    let state = state_with(vec![
        tree.path("Documents").to_string_lossy().into_owned(),
        tree.path("clip.mp4").to_string_lossy().into_owned(),
    ]);
    let target = sharelan::mounts::resolve(&state, "").unwrap();
    let files = sharelan::ziputil::zip_entries(&state, target.as_deref());
    let mut arcs: Vec<String> = files.iter().map(|(_, arc)| arc.clone()).collect();
    arcs.sort();
    assert!(arcs[0].starts_with("Documents/"), "{:?}", arcs);
    assert!(arcs.iter().any(|arc| arc == "clip.mp4"), "{:?}", arcs);
}

#[test]
fn unicode_names_use_the_utf8_flag() {
    let tree = Tree::new();
    let state = state_with(Vec::new());
    let files = walk_files(&state, &tree.path("Documents"), "");
    let plan = build_zip_plan(&state, &files).unwrap();
    let bytes = emit(&plan, 0, plan.total);
    // The local file header of the unicode-named entry carries the UTF-8 flag (0x800).
    let needle = "archive/coffee \u{2615}.txt";
    let position = bytes
        .windows(needle.len())
        .position(|window| window == needle.as_bytes())
        .expect("the name is in the zip");
    // The name starts 30 bytes into the local header, the flags 6 bytes into it.
    let flags = u16::from_le_bytes([bytes[position - 24], bytes[position - 23]]);
    assert_eq!(flags & 0x0800, 0x0800);
}
