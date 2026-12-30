//! Everything shared between the HTTP handlers, the console and the banner.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, RwLock};

use crate::network::Addr;
use crate::ziputil::ZipPlan;

pub const APP: &str = "lanshare";
pub const CHUNK: usize = 1 << 20;
pub const ZIP64_LIMIT: u64 = 0xFFFF_FFFF;
pub const SESSION_TTL: i64 = 86_400;
pub const THUMB_CACHE_MAX: usize = 500;

pub const IMAGE_EXT: &[&str] = &[
    ".jpg", ".jpeg", ".png", ".gif", ".webp", ".svg", ".bmp", ".tif", ".tiff", ".avif",
];
pub const VIDEO_EXT: &[&str] = &[
    ".mp4", ".mov", ".mkv", ".webm", ".avi", ".m4v", ".mpg", ".mpeg",
];
pub const AUDIO_EXT: &[&str] = &[".mp3", ".m4a", ".wav", ".flac", ".ogg", ".aac", ".opus"];

/// Extensions the browser renders inline instead of downloading.
pub fn inline_ext(ext: &str) -> bool {
    IMAGE_EXT.contains(&ext)
        || VIDEO_EXT.contains(&ext)
        || AUDIO_EXT.contains(&ext)
        || matches!(ext, ".pdf" | ".txt" | ".md")
}

/// Windows refuses these names, whatever the extension.
pub fn win_reserved(stem: &str) -> bool {
    let lower = stem.to_ascii_lowercase();
    matches!(lower.as_str(), "con" | "prn" | "aux" | "nul")
        || (lower.len() == 4
            && (lower.starts_with("com") || lower.starts_with("lpt"))
            && lower.as_bytes()[3].is_ascii_digit()
            && lower.as_bytes()[3] != b'0')
}

/// The cache key for a file: its path plus the size and mtime it had when cached.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FileKey {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FailRec {
    pub fails: u32,
    pub locked_until: f64,
    pub round: u32,
    pub last_attempt: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZipSig {
    pub count: usize,
    pub total: u64,
    pub newest: i64,
}

/// The immutable part of the configuration (the CLI flags).
#[derive(Clone, Debug)]
pub struct Config {
    pub paths: Vec<String>,
    pub port: u16,
    pub host: String,
    pub ip: Option<String>,
    pub code: Option<String>,
    pub code_len: usize,
    pub max_upload: u64,
    pub read_only: bool,
    pub hidden: bool,
    pub no_qr: bool,
    pub zip_resume_limit: u64,
    pub no_caffeinate: bool,
}

/// The mutable part: what is shared, and who is allowed in.
pub struct Inner {
    pub mounts: Vec<(String, PathBuf)>,
    pub code: String,
    pub sessions: HashMap<String, f64>,
    pub fails: HashMap<String, FailRec>,
    pub global_fails: u32,
    pub initial_path: String,
    pub single_file: Option<String>,
    pub base_url: String,
    pub single_root: bool,
    pub addresses: Vec<Addr>,
    pub revision: u64,
    /// The port the server actually ended up on (the requested one may be taken).
    pub port: u16,
}

impl Inner {
    pub fn new() -> Self {
        Inner {
            mounts: Vec::new(),
            code: String::new(),
            sessions: HashMap::new(),
            fails: HashMap::new(),
            global_fails: 0,
            initial_path: String::new(),
            single_file: None,
            base_url: String::new(),
            single_root: false,
            addresses: Vec::new(),
            revision: 0,
            port: 0,
        }
    }
}

impl Default for Inner {
    fn default() -> Self {
        Inner::new()
    }
}

pub struct Caches {
    pub crc: Mutex<HashMap<FileKey, u32>>,
    pub hash: Mutex<HashMap<FileKey, String>>,
    pub thumb: Mutex<HashMap<FileKey, (Vec<u8>, &'static str)>>,
    pub zip: Mutex<HashMap<String, (ZipSig, ZipPlan, u64)>>,
}

impl Caches {
    fn new() -> Self {
        Caches {
            crc: Mutex::new(HashMap::new()),
            hash: Mutex::new(HashMap::new()),
            thumb: Mutex::new(HashMap::new()),
            zip: Mutex::new(HashMap::new()),
        }
    }
}

/// The single global state object, shared by every part of the app.
pub struct AppState {
    pub cfg: Config,
    pub inner: RwLock<Inner>,
    pub caches: Caches,
}

impl AppState {
    pub fn new(cfg: Config) -> Self {
        AppState {
            cfg,
            inner: RwLock::new(Inner::new()),
            caches: Caches::new(),
        }
    }

    /// Read the shared state. The lock is only ever held for a few instructions.
    pub fn read<R>(&self, f: impl FnOnce(&Inner) -> R) -> R {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        f(&guard)
    }

    /// Change the shared state.
    pub fn write<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        f(&mut guard)
    }

    /// The mount with that display name, if there is one.
    pub fn mount_path(&self, name: &str) -> Option<PathBuf> {
        self.read(|inner| {
            inner
                .mounts
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, p)| p.clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_extensions_cover_images_video_audio_and_text() {
        assert!(inline_ext(".jpg"));
        assert!(inline_ext(".mp4"));
        assert!(inline_ext(".mp3"));
        assert!(inline_ext(".pdf"));
        assert!(inline_ext(".txt"));
        assert!(!inline_ext(".zip"));
        assert!(!inline_ext(".bin"));
    }

    #[test]
    fn windows_reserved_names_are_detected() {
        assert!(win_reserved("CON"));
        assert!(win_reserved("nul"));
        assert!(win_reserved("com1"));
        assert!(win_reserved("LPT9"));
        assert!(!win_reserved("com0"));
        assert!(!win_reserved("console"));
        assert!(!win_reserved("report"));
    }
}
