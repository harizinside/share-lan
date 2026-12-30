//! Mounts: the mapping from a shared path to the display name a recipient sees,
//! plus the path-traversal guard that keeps every request inside its mount.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::state::{win_reserved, AppState};
use crate::state::{AUDIO_EXT, IMAGE_EXT, VIDEO_EXT};

#[derive(Debug)]
pub enum ResolveErr {
    /// The mount (or a file inside it) doesn't exist.
    Missing,
    /// The path points outside every mount - 403.
    Denied,
}

/// The name and path of one shared item.
pub type Mount = (String, PathBuf);
/// A path that could not be shared, with the reason.
pub type BadPath = (String, String);
/// The result of adding paths: what was added, what was already there, what failed.
pub type AddResult = (Vec<Mount>, Vec<String>, Vec<BadPath>);

/// One row of a directory listing.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub dir: bool,
    pub size: Option<u64>,
    pub mtime: i64,
    pub kind: &'static str,
}

/// Lexical normalisation: collapse "." and "..".
pub fn normpath(path: &Path) -> PathBuf {
    let mut prefix: Option<OsString> = None;
    let mut rooted = false;
    let mut parts: Vec<OsString> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => prefix = Some(p.as_os_str().to_os_string()),
            Component::RootDir => rooted = true,
            Component::CurDir => {}
            Component::ParentDir => {
                match parts.last() {
                    Some(last) if last != ".." => {
                        parts.pop();
                        continue;
                    }
                    Some(_) => {}
                    None => {
                        if rooted || prefix.is_some() {
                            continue;
                        }
                    }
                }
                parts.push(OsString::from(".."));
            }
            Component::Normal(n) => parts.push(n.to_os_string()),
        }
    }
    let mut out = PathBuf::new();
    if let Some(p) = prefix {
        out.push(p);
    }
    if rooted {
        out.push(Component::RootDir.as_os_str());
    }
    for part in parts {
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// Windows' `\\?\` prefix is an implementation detail - strip it so paths compare equal.
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path
    }
}

/// Resolve symlinks and "..", like `os.path.realpath`. Works for paths that don't exist yet.
pub fn realpath(path: &Path) -> PathBuf {
    let norm = normpath(path);
    let mut suffix: Vec<OsString> = Vec::new();
    let mut current = norm.clone();
    loop {
        match std::fs::canonicalize(&current) {
            Ok(resolved) => {
                let mut out = strip_verbatim(resolved);
                for part in suffix.iter().rev() {
                    out.push(part);
                }
                return out;
            }
            Err(_) => {
                let Some(name) = current.file_name().map(|n| n.to_os_string()) else {
                    break;
                };
                suffix.push(name);
                let Some(parent) = current.parent().map(|p| p.to_path_buf()) else {
                    break;
                };
                if parent.as_os_str().is_empty() {
                    break;
                }
                current = parent;
            }
        }
    }
    norm
}

/// `~` and `~/...` mean the user's home directory.
pub fn expand_user(raw: &str) -> PathBuf {
    if raw == "~" {
        return home_dir();
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return home_dir().join(rest);
    }
    PathBuf::from(raw)
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Does this path component look like a Windows drive spec (`C:`)? Elsewhere that is just
/// an ordinary file name.
fn looks_like_drive(part: &str) -> bool {
    if cfg!(not(windows)) {
        return false;
    }
    let bytes = part.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// `'<mount>/<rest/of/path>'` -> absolute path, guaranteed to stay inside its mount.
pub fn resolve(state: &AppState, p: &str) -> Result<Option<PathBuf>, ResolveErr> {
    let cleaned = p.replace('\\', "/");
    let parts: Vec<&str> = cleaned
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if parts.is_empty() {
        return Ok(None); // virtual root = the mount list
    }
    let base = state.mount_path(parts[0]).ok_or(ResolveErr::Missing)?;
    if parts.len() == 1 {
        return Ok(Some(base));
    }
    let mut target = base.clone();
    for part in &parts[1..] {
        if looks_like_drive(part) {
            return Err(ResolveErr::Denied);
        }
        target.push(part);
    }
    let target = realpath(&target);
    if target != base && !target.starts_with(&base) {
        // blocks both "../" and symlinks that point outside the mount
        return Err(ResolveErr::Denied);
    }
    Ok(Some(target))
}

/// Can this resolved target be used to store an upload? `None` = virtual root.
pub fn can_upload_here(state: &AppState, target: Option<&Path>) -> bool {
    match target {
        Some(path) => !state.cfg.read_only && path.is_dir() && is_writable(path),
        None => false,
    }
}

/// Ask the system whether *this user* has access - the mode bits alone don't say who
/// they apply to.
#[cfg(unix)]
fn has_access(path: &Path, mode: libc::c_int) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: the path is a valid NUL-terminated string.
    unsafe { libc::access(path.as_ptr(), mode) == 0 }
}

#[cfg(unix)]
pub fn is_writable(path: &Path) -> bool {
    has_access(path, libc::W_OK)
}

#[cfg(not(unix))]
pub fn is_writable(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| !m.permissions().readonly())
        .unwrap_or(false)
}

/// Dotfiles and in-progress uploads stay out of the listing unless `--hidden` is on.
pub fn visible(state: &AppState, name: &str) -> bool {
    if name.ends_with(".part") {
        return false;
    }
    state.cfg.hidden || !name.starts_with('.')
}

fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    match meta.modified() {
        Ok(time) => match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        },
        Err(_) => 0,
    }
}

pub fn kind_of(name: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "dir";
    }
    let ext = extension_of(name);
    let ext = ext.as_str();
    if IMAGE_EXT.contains(&ext) {
        "image"
    } else if VIDEO_EXT.contains(&ext) {
        "video"
    } else if AUDIO_EXT.contains(&ext) {
        "audio"
    } else if matches!(
        ext,
        ".zip"
            | ".rar"
            | ".7z"
            | ".tar"
            | ".gz"
            | ".bz2"
            | ".xz"
            | ".dmg"
            | ".iso"
            | ".pkg"
            | ".deb"
            | ".rpm"
            | ".exe"
            | ".msi"
            | ".apk"
            | ".appimage"
    ) {
        "archive"
    } else if matches!(ext, ".xls" | ".xlsx" | ".xlsm" | ".csv" | ".ods") {
        "xls"
    } else if matches!(ext, ".ppt" | ".pptx" | ".pptm" | ".odp") {
        "ppt"
    } else if matches!(
        ext,
        ".sql" | ".db" | ".sqlite" | ".sqlite3" | ".db3" | ".dbf"
    ) {
        "sql"
    } else if matches!(
        ext,
        ".pdf" | ".doc" | ".docx" | ".docm" | ".odt" | ".txt" | ".md" | ".rtf"
    ) {
        "doc"
    } else if matches!(
        ext,
        ".py"
            | ".js"
            | ".ts"
            | ".tsx"
            | ".jsx"
            | ".json"
            | ".html"
            | ".css"
            | ".go"
            | ".rs"
            | ".c"
            | ".h"
            | ".cpp"
            | ".java"
            | ".rb"
            | ".php"
            | ".sh"
            | ".yml"
            | ".yaml"
            | ".toml"
    ) {
        "code"
    } else {
        "file"
    }
}

/// The lower-cased extension including the dot ("" when there is none).
pub fn extension_of(name: &str) -> String {
    match name.rfind('.') {
        Some(dot) => name[dot..].to_ascii_lowercase(),
        None => String::new(),
    }
}

pub fn entry_of(name: &str, full: &Path, rel: &str) -> Option<Entry> {
    let meta = std::fs::metadata(full).ok()?;
    let is_dir = meta.is_dir();
    Some(Entry {
        name: name.to_string(),
        path: rel.to_string(),
        dir: is_dir,
        size: if is_dir { None } else { Some(meta.len()) },
        mtime: mtime_secs(&meta),
        kind: kind_of(name, is_dir),
    })
}

/// The contents of a folder. `p` empty and `target` None = the list of mounts.
pub fn list_entries(
    state: &AppState,
    p: &str,
    target: Option<&Path>,
) -> Result<Vec<Entry>, ResolveErr> {
    let mut out: Vec<Entry> = Vec::new();
    match target {
        None => {
            for (name, full) in state.read(|inner| inner.mounts.clone()) {
                if let Some(entry) = entry_of(&name, &full, &name) {
                    out.push(entry);
                }
            }
        }
        Some(dir) => {
            if !dir.is_dir() {
                return Err(ResolveErr::Missing);
            }
            let Ok(read) = std::fs::read_dir(dir) else {
                return Err(ResolveErr::Missing);
            };
            for entry in read.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !visible(state, &name) {
                    continue;
                }
                let rel = if p.is_empty() {
                    name.clone()
                } else {
                    format!("{p}/{name}")
                };
                if let Some(entry) = entry_of(&name, &entry.path(), &rel) {
                    out.push(entry);
                }
            }
        }
    }
    out.sort_by(|a, b| {
        b.dir
            .cmp(&a.dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

/// Every file under `target`, in stable order: `(absolute path, name inside the archive)`.
pub fn walk_files(state: &AppState, target: &Path, prefix: &str) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    if target.is_file() {
        let arc = if prefix.is_empty() {
            target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            prefix.to_string()
        };
        out.push((target.to_path_buf(), arc));
        return out;
    }
    walk(state, target, prefix, "", &mut out);
    out
}

fn walk(state: &AppState, dir: &Path, prefix: &str, rel: &str, out: &mut Vec<(PathBuf, String)>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            // A symlink to a file is shared; a symlink to a folder is listed but never
            // walked into, so a link can't pull in content from outside the tree.
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.is_file() && visible(state, &name) {
                files.push((name, path));
            }
            continue;
        }
        if file_type.is_dir() {
            if visible(state, &name) {
                dirs.push((name, path));
            }
            continue;
        }
        if visible(state, &name) {
            files.push((name, path));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, path) in files {
        let arc = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        let arc = if prefix.is_empty() {
            arc
        } else {
            format!("{prefix}/{arc}")
        };
        out.push((path, arc));
    }
    for (name, path) in dirs {
        let sub = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        walk(state, &path, prefix, &sub, out);
    }
}

/// `(file count, total bytes, was it cut short?)` - time-boxed so startup never hangs.
pub fn dir_stats(state: &AppState, target: &Path, budget: Duration) -> (usize, u64, bool) {
    if target.is_file() {
        return (
            1,
            std::fs::metadata(target).map(|m| m.len()).unwrap_or(0),
            false,
        );
    }
    let deadline = Instant::now() + budget;
    let mut count = 0usize;
    let mut size = 0u64;
    let mut cut = false;
    stats_walk(state, target, &deadline, &mut count, &mut size, &mut cut);
    (count, size, cut)
}

fn stats_walk(
    state: &AppState,
    dir: &Path,
    deadline: &Instant,
    count: &mut usize,
    size: &mut u64,
    cut: &mut bool,
) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if visible(state, &name) {
                stats_walk(state, &path, deadline, count, size, cut);
            }
        } else if visible(state, &name) {
            if let Ok(meta) = std::fs::metadata(&path) {
                if meta.is_file() {
                    *size += meta.len();
                    *count += 1;
                }
            }
        }
        if Instant::now() > *deadline {
            *cut = true;
            return;
        }
    }
}

/// Stats used to decide the ZIP strategy. `None` = every mount.
pub fn total_stats(state: &AppState, target: Option<&Path>) -> (usize, u64, bool) {
    match target {
        Some(path) => dir_stats(state, path, Duration::from_secs(2)),
        None => {
            let mut count = 0usize;
            let mut size = 0u64;
            let mut cut = false;
            for (_, full) in state.read(|inner| inner.mounts.clone()) {
                let (c, s, t) = dir_stats(state, &full, Duration::from_secs(1));
                count += c;
                size += s;
                cut = cut || t;
            }
            (count, size, cut)
        }
    }
}

/// `report.pdf` -> ("report", ".pdf") - a leading dot is part of the name, not an extension.
fn splitext(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.') else {
        return (name, "");
    };
    let mut i = 0;
    while i < dot {
        if name.as_bytes()[i] != b'.' {
            return (&name[..dot], &name[dot..]);
        }
        i += 1;
    }
    (name, "")
}

/// A filename from outside is never trusted at all.
pub fn safe_upload_name(raw: &str) -> String {
    let decoded = percent_encoding::percent_decode_str(raw).decode_utf8_lossy();
    let name = decoded.replace('\\', "/");
    let name = name.rsplit('/').next().unwrap_or("").to_string();
    let name: String = name
        .chars()
        .filter(|c| *c >= ' ' && *c != '\u{7f}')
        .collect();
    let name = name.trim().trim_matches('.').to_string();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = if name.is_empty() || name == "." || name == ".." {
        "upload".to_string()
    } else {
        name
    };
    let (stem, ext) = splitext(&name);
    let mut stem = stem.to_string();
    if win_reserved(&stem) {
        stem = format!("_{stem}");
    }
    if stem.chars().count() > 200 {
        stem = stem.chars().take(200).collect();
    }
    let mut ext = ext.to_string();
    if ext.eq_ignore_ascii_case(".part") {
        ext = ".part.bin".to_string();
    }
    format!("{stem}{}", ext.chars().take(20).collect::<String>())
}

/// A display name that doesn't collide with the ones already taken.
pub fn unique_name(name: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == name) {
        return name.to_string();
    }
    let (stem, ext) = splitext(name);
    let mut i = 2;
    loop {
        let candidate = format!("{stem} ({i}){ext}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        i += 1;
    }
}

/// The display name for a shared path: its folder name, or the file name.
fn display_name(path: &Path) -> String {
    let text = path.to_string_lossy();
    let trimmed = text.trim_end_matches(['/', '\\']);
    let base = Path::new(trimmed)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if base.is_empty() {
        text.replace(['/', '\\'], "_")
    } else {
        base
    }
}

/// Build the mount table. Returns the bad paths so the caller can report them.
pub fn build_mounts(paths: &[String]) -> (Vec<Mount>, Vec<BadPath>) {
    let mut mounts: Vec<(String, PathBuf)> = Vec::new();
    let mut bad = Vec::new();
    for raw in paths {
        let path = realpath(&expand_user(raw));
        if !path.exists() {
            bad.push((raw.clone(), "not found".to_string()));
            continue;
        }
        if !is_readable(&path) {
            bad.push((raw.clone(), "not readable".to_string()));
            continue;
        }
        let name = unique_name(&display_name(&path), &mount_names(&mounts));
        mounts.push((name, path));
    }
    (mounts, bad)
}

pub fn mount_names(mounts: &[Mount]) -> Vec<String> {
    mounts.iter().map(|(n, _)| n.clone()).collect()
}

#[cfg(unix)]
fn is_readable(path: &Path) -> bool {
    has_access(path, libc::R_OK)
}

#[cfg(not(unix))]
fn is_readable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok()
}

/// Work out the shape of the shared list. Called whenever that list changes.
pub fn recompute(state: &AppState) {
    let mounts = state.read(|inner| inner.mounts.clone());
    let single_root = mounts.len() == 1 && mounts[0].1.is_dir();
    let single_file = if mounts.len() == 1 && mounts[0].1.is_file() {
        Some(mounts[0].0.clone())
    } else {
        None
    };
    let initial_path = if single_root {
        mounts[0].0.clone()
    } else {
        String::new()
    };
    state.write(|inner| {
        inner.single_root = single_root;
        inner.single_file = single_file;
        inner.initial_path = initial_path;
        inner.revision += 1;
    });
}

/// Add paths to the shared list while the server is running.
///
/// Only the path itself is stored. No file is ever copied anywhere - data is read
/// straight from its original location whenever someone downloads it.
pub fn add_paths(state: &AppState, raws: &[String]) -> AddResult {
    let mut added = Vec::new();
    let mut skipped = Vec::new();
    let mut bad = Vec::new();
    {
        let mut inner = state.inner.write().unwrap_or_else(|e| e.into_inner());
        let mut have: Vec<PathBuf> = inner.mounts.iter().map(|(_, p)| p.clone()).collect();
        for raw in raws {
            let path = realpath(&expand_user(raw));
            if !path.exists() {
                bad.push((raw.clone(), "not found".to_string()));
            } else if !is_readable(&path) {
                bad.push((raw.clone(), "not readable".to_string()));
            } else if have.contains(&path) {
                skipped.push(raw.clone());
            } else {
                let taken = mount_names(&inner.mounts);
                let name = unique_name(&display_name(&path), &taken);
                inner.mounts.push((name.clone(), path.clone()));
                have.push(path.clone());
                added.push((name, path));
            }
        }
    }
    if !added.is_empty() {
        recompute(state);
    }
    (added, skipped, bad)
}

/// Remove one item from the shared list - by its name or its list index.
pub fn remove_mount(state: &AppState, key: &str) -> Option<String> {
    let removed = {
        let mut inner = state.inner.write().unwrap_or_else(|e| e.into_inner());
        let names = mount_names(&inner.mounts);
        let name = if inner.mounts.iter().any(|(n, _)| n == key) {
            Some(key.to_string())
        } else {
            key.parse::<usize>()
                .ok()
                .filter(|i| *i >= 1 && *i <= names.len())
                .map(|i| names[i - 1].clone())
        };
        if let Some(name) = &name {
            inner.mounts.retain(|(n, _)| n != name);
        }
        name
    };
    if removed.is_some() {
        recompute(state);
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitext_keeps_leading_dots_with_the_stem() {
        assert_eq!(splitext("report.pdf"), ("report", ".pdf"));
        assert_eq!(splitext("archive.tar.gz"), ("archive.tar", ".gz"));
        assert_eq!(splitext(".bashrc"), (".bashrc", ""));
        assert_eq!(splitext("..bashrc"), ("..bashrc", ""));
        assert_eq!(splitext("noext"), ("noext", ""));
    }

    #[test]
    fn normpath_collapses_dot_segments() {
        assert_eq!(
            normpath(Path::new("a/b/../c")),
            PathBuf::from(if cfg!(windows) { "a\\c" } else { "a/c" })
        );
        assert_eq!(normpath(Path::new("a/./b")), PathBuf::from("a/b"));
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
        let out = safe_upload_name("a\u{0}b.txt");
        assert!(!out.contains('\u{0}'));
        let out = safe_upload_name("a\nb.txt");
        assert!(!out.contains('\n'));
    }

    #[test]
    fn safe_upload_name_limits_length() {
        let result = safe_upload_name(&format!("{}.txt", "A".repeat(500)));
        assert!(splitext(&result).0.chars().count() <= 200);
    }

    #[test]
    fn safe_upload_name_avoids_part_collision() {
        assert!(!safe_upload_name("disguise.part").ends_with(".part"));
    }

    #[test]
    fn unique_name_differentiates_duplicate_basenames() {
        let taken = vec!["report.pdf".to_string()];
        assert_eq!(unique_name("report.pdf", &taken), "report (2).pdf");
        let taken = vec!["report.pdf".to_string(), "report (2).pdf".to_string()];
        assert_eq!(unique_name("report.pdf", &taken), "report (3).pdf");
    }
}
