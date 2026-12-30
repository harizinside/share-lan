//! Size formatting, ANSI colours and the log/die helpers.
//!
//! The colours turn themselves off when stdout isn't a terminal (or `NO_COLOR` is set),
//! exactly like the Python version did.

use std::io::IsTerminal;
use std::sync::LazyLock;

pub fn human(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1024.0 || unit == "TB" {
            return if unit == "B" {
                format!("{v:.0} {unit}")
            } else {
                format!("{v:.1} {unit}")
            };
        }
        v /= 1024.0;
    }
    unreachable!()
}

/// A size that couldn't be parsed.
#[derive(Debug)]
pub struct ParseSizeError(pub String);

impl std::fmt::Display for ParseSizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ParseSizeError {}

/// `500`, `10K`, `2M`, `20G`, `1.5G`, `4 g` -> a byte count.
pub fn parse_size(text: &str) -> Result<u64, ParseSizeError> {
    let bad = || {
        ParseSizeError(format!(
            "couldn't parse size: {text:?} (example: 500M, 20G)"
        ))
    };
    let raw = text.trim();
    let bytes = raw.as_bytes();
    let mut digits = 0usize;
    while digits < bytes.len() && (bytes[digits].is_ascii_digit() || bytes[digits] == b'.') {
        digits += 1;
    }
    let (num, rest) = raw.split_at(digits);
    let num = num.trim();
    if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err(bad());
    }
    let value: f64 = num.parse().map_err(|_| bad())?;
    let suffix = rest.trim().to_ascii_lowercase();
    let suffix = suffix.strip_suffix('b').unwrap_or(&suffix);
    let mult: u64 = match suffix {
        "" => 1,
        "k" => 1 << 10,
        "m" => 1 << 20,
        "g" => 1 << 30,
        "t" => 1 << 40,
        _ => return Err(bad()),
    };
    Ok((value * mult as f64) as u64)
}

/// Make the Windows console render ANSI colours and Unicode symbols.
///
/// Switches the console to the UTF-8 code page and enables virtual terminal processing.
/// A no-op that returns true everywhere else.
#[cfg(windows)]
fn setup_windows_console() -> bool {
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, SetConsoleMode, SetConsoleOutputCP,
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_OUTPUT_HANDLE,
    };
    unsafe {
        SetConsoleOutputCP(65001);
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() {
            return false;
        }
        let mut mode = 0u32;
        if GetConsoleMode(handle, &mut mode) == 0 {
            return false;
        }
        SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

#[cfg(not(windows))]
fn setup_windows_console() -> bool {
    true
}

fn color_enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        std::io::stdout().is_terminal()
            && std::env::var_os("NO_COLOR").is_none()
            && setup_windows_console()
    });
    *ON
}

pub struct C;

impl C {
    fn wrap(code: &str, s: &str) -> String {
        if color_enabled() {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }
    pub fn dim(s: &str) -> String {
        Self::wrap("2", s)
    }
    pub fn bold(s: &str) -> String {
        Self::wrap("1", s)
    }
    pub fn accent(s: &str) -> String {
        Self::wrap("38;5;141", s)
    }
    pub fn ok(s: &str) -> String {
        Self::wrap("38;5;114", s)
    }
    pub fn warn(s: &str) -> String {
        Self::wrap("38;5;214", s)
    }
    pub fn bad(s: &str) -> String {
        Self::wrap("38;5;203", s)
    }
}

/// A timestamped server log line. Silenced in tests by replacing this function.
pub fn log(msg: &str) {
    let stamp = chrono::Local::now().format("%H:%M:%S");
    println!("{}  {}", C::dim(&stamp.to_string()), msg);
}

pub fn die(msg: &str) -> ! {
    eprintln!("\n  {} {}\n", C::bad("✗"), msg);
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_formats_like_the_python_version() {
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
        assert!(parse_size("12X").is_err());
        assert!(parse_size("").is_err());
    }
}
