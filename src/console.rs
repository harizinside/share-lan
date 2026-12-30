//! The interactive `ls`/`rm`/`qr`/`q` REPL that runs on stdin while the server serves
//! requests, letting users add or remove shared paths without restarting.

use std::io::{BufRead, IsTerminal};

use crate::banner::print_banner;
use crate::fmt::{human, C};
use crate::mounts::{add_paths, dir_stats, remove_mount};
use crate::state::AppState;

pub const CONSOLE_HELP: &str = "
  Drag a file/folder from Finder into this window then Enter to add it.
  Or type the path directly. Multiple at once works too.

    ls          show what's currently shared
    rm <name>   remove one (you can use its list index, e.g. rm 2)
    qr          reprint the address + QR
    q           stop the server
";

/// Safe to read stdin? A process running in the background must not read from the
/// terminal - it can get SIGTTIN and stop itself. Pipes/files are always fine.
pub fn console_available() -> bool {
    let stdin = std::io::stdin();
    console_allowed(stdin.is_terminal(), in_foreground())
}

/// The two things that decide whether commands may be read.
pub fn console_allowed(is_terminal: bool, is_foreground: bool) -> bool {
    !is_terminal || is_foreground
}

/// On Unix, reading from a terminal that isn't in the foreground would suspend us.
#[cfg(unix)]
fn in_foreground() -> bool {
    // SAFETY: both calls only read the process/terminal state.
    unsafe {
        let foreground = libc::tcgetpgrp(libc::STDIN_FILENO);
        foreground != -1 && foreground == libc::getpgrp()
    }
}

#[cfg(not(unix))]
fn in_foreground() -> bool {
    true
}

fn print_shared(state: &AppState) {
    let mounts = state.read(|inner| inner.mounts.clone());
    if mounts.is_empty() {
        println!("\n  {}\n", C::dim("Nothing shared yet."));
        return;
    }
    println!();
    for (index, (name, full)) in mounts.iter().enumerate() {
        let (count, size, cut) = dir_stats(state, full, std::time::Duration::from_millis(400));
        let info = if full.is_dir() {
            format!(
                "{count}{} file, {}{}",
                if cut { "+" } else { "" },
                human(size),
                if cut { "+" } else { "" }
            )
        } else {
            human(size)
        };
        println!(
            "  {} {name}  {}",
            C::dim(&format!("{}.", index + 1)),
            C::dim(&format!("({info})"))
        );
    }
    println!();
}

/// Read commands from stdin while the server is running.
pub fn console_loop(state: std::sync::Arc<AppState>, shutdown: tokio::sync::oneshot::Sender<()>) {
    let stdin = std::io::stdin();
    console_loop_from(state, shutdown, stdin.lock());
}

/// The same loop, reading from any source - the tests use this one.
pub fn console_loop_from<R: BufRead>(
    state: std::sync::Arc<AppState>,
    shutdown: tokio::sync::oneshot::Sender<()>,
    mut reader: R,
) {
    let mut line = String::new();
    loop {
        line.clear();
        // read_line, not iterating the file object - iterating buffers and lines can
        // get stuck waiting until the buffer fills up.
        match reader.read_line(&mut line) {
            Ok(0) => return, // stdin closed: the server keeps running, just can't take commands
            Ok(_) => {}
            Err(_) => return,
        }
        let input = line.trim();
        if input.is_empty() {
            continue;
        }
        let low = input.to_ascii_lowercase();
        match low.as_str() {
            "q" | "quit" | "exit" => {
                let _ = shutdown.send(());
                return;
            }
            "?" | "h" | "help" => println!("{CONSOLE_HELP}"),
            "ls" => print_shared(&state),
            "qr" => print_banner(&state, true),
            _ => {
                if let Some(rest) = input.strip_prefix("rm ") {
                    let key = rest.trim();
                    match remove_mount(&state, key) {
                        Some(name) => {
                            println!("  {} {name}  {}", C::warn("−"), C::dim("removed"));
                            print_shared(&state);
                        }
                        None => println!("  {} Not found: {key}", C::bad("✗")),
                    }
                    continue;
                }
                let tokens = split_paths(input);
                let (added, skipped, bad) = add_paths(&state, &tokens);
                for (name, full) in &added {
                    let (count, size, _) =
                        dir_stats(&state, full, std::time::Duration::from_millis(400));
                    let info = if full.is_dir() {
                        format!("{count} file, {}", human(size))
                    } else {
                        human(size)
                    };
                    println!("  {} {name}  {}", C::ok("+"), C::dim(&format!("({info})")));
                }
                for raw in skipped {
                    println!(
                        "  {} {}",
                        C::dim("·"),
                        C::dim(&format!("{raw} already shared"))
                    );
                }
                for (raw, why) in bad {
                    println!("  {} {raw}  {}", C::bad("✗"), C::dim(&format!("({why})")));
                }
                if !added.is_empty() {
                    let total = state.read(|inner| inner.mounts.len());
                    println!(
                        "  {}",
                        C::dim(&format!(
                            "Now sharing {total} item(s). Anyone with the page open"
                        ))
                    );
                    println!("  {}", C::dim("will see it within a few seconds."));
                }
            }
        }
    }
}

/// Split a command line into paths, honouring quotes. Unbalanced quotes make the
/// whole line one path.
fn split_paths(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut has_content = false;
    let mut balanced = true;
    for ch in line.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                    has_content = true;
                } else if ch.is_whitespace() {
                    if has_content {
                        out.push(std::mem::take(&mut current));
                        has_content = false;
                    }
                } else {
                    current.push(ch);
                    has_content = true;
                }
            }
        }
    }
    if quote.is_some() {
        balanced = false;
    }
    if !balanced {
        // Unbalanced quotes: treat the whole line as one path.
        return vec![line.to_string()];
    }
    if has_content {
        out.push(current);
    }
    if out.is_empty() {
        out.push(line.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_split_on_whitespace() {
        assert_eq!(split_paths("a b"), vec!["a", "b"]);
        assert_eq!(split_paths("  a   b  "), vec!["a", "b"]);
    }

    #[test]
    fn quoted_paths_stay_together() {
        assert_eq!(split_paths("\"my folder\" b"), vec!["my folder", "b"]);
        assert_eq!(split_paths("'a b'"), vec!["a b"]);
    }

    #[test]
    fn unbalanced_quotes_keep_the_line_together() {
        assert_eq!(split_paths("\"my folder"), vec!["\"my folder"]);
    }
}
