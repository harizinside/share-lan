//! Tests for the console: the ls/rm/qr/q REPL that runs on stdin.

mod common;

use std::io::Cursor;
use std::sync::Arc;

use common::{mount_names, state_with, Tree};
use sharelan::console::{console_allowed, console_loop_from, CONSOLE_HELP};
use sharelan::state::AppState;

/// Run the loop over a fixed list of lines. Returns whether the server was asked to stop.
fn run_loop(state: Arc<AppState>, lines: &[&str]) -> bool {
    let (sender, mut receiver) = tokio::sync::oneshot::channel::<()>();
    let mut text = String::new();
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    console_loop_from(state, sender, Cursor::new(text.into_bytes()));
    receiver.try_recv().is_ok()
}

fn configured(tree: &Tree) -> Arc<AppState> {
    state_with(vec![
        tree.path("Documents").to_string_lossy().into_owned(),
        tree.path("Gallery").to_string_lossy().into_owned(),
    ])
}

#[test]
fn console_is_not_used_on_a_background_terminal() {
    assert!(console_allowed(false, true)); // pipes and files are always safe to read
    assert!(console_allowed(false, false));
    assert!(!console_allowed(true, false)); // a background process must not read
    assert!(console_allowed(true, true));
}

#[test]
fn quit_stops_the_server() {
    let tree = Tree::new();
    let state = configured(&tree);
    assert!(run_loop(state, &["q"]));
}

#[test]
fn blank_lines_are_skipped() {
    let tree = Tree::new();
    let state = configured(&tree);
    assert!(run_loop(state, &["", "   ", "q"]));
}

#[test]
fn eof_returns_without_stopping_the_server() {
    let tree = Tree::new();
    let state = configured(&tree);
    assert!(!run_loop(state, &[]));
}

#[test]
fn a_path_can_be_added_by_drag_and_drop() {
    let tree = Tree::new();
    let state = configured(&tree);
    let other = tree.path("other").to_string_lossy().into_owned();
    run_loop(state.clone(), &[&other, "q"]);
    assert!(mount_names(&state).contains(&"other".to_string()));
}

#[test]
fn an_unknown_path_is_reported_but_does_not_crash() {
    let tree = Tree::new();
    let state = configured(&tree);
    let ghost = tree.path("ghost").to_string_lossy().into_owned();
    assert!(run_loop(state.clone(), &[&ghost, "q"]));
    assert!(!mount_names(&state).contains(&"ghost".to_string()));
}

#[test]
fn mounts_are_removed_by_name_and_by_index() {
    let tree = Tree::new();
    let state = configured(&tree);
    assert!(mount_names(&state).contains(&"Documents".to_string()));
    run_loop(state.clone(), &["rm Documents", "q"]);
    assert!(!mount_names(&state).contains(&"Documents".to_string()));
    let remaining = mount_names(&state)[0].clone();
    run_loop(state.clone(), &["rm 1", "q"]);
    assert!(!mount_names(&state).contains(&remaining));
}

#[test]
fn removing_an_unknown_name_reports_an_error() {
    let tree = Tree::new();
    let state = configured(&tree);
    // The loop still reaches "q" afterwards.
    assert!(run_loop(state, &["rm does-not-exist", "q"]));
}

#[test]
fn unbalanced_quotes_are_treated_as_a_literal_path() {
    let tree = Tree::new();
    let state = configured(&tree);
    assert!(run_loop(state, &["\"no path like this exists", "q"]));
}

#[test]
fn the_help_mentions_every_command() {
    for command in ["ls", "rm", "qr", "q"] {
        assert!(CONSOLE_HELP.contains(command), "{command} missing");
    }
}
