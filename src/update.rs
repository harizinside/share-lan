//! `sharelan update` - replace this binary with the newest GitHub release.

use std::path::PathBuf;

use sha2::{Digest, Sha256};

const REPO: &str = "harizinside/share-lan";
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/harizinside/share-lan/releases/latest";

pub fn installed_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// The release asset that matches this machine.
pub fn asset_name() -> String {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        "x86" => "i686",
        "arm" => "armv7",
        other => other,
    };
    match std::env::consts::OS {
        "windows" => format!("sharelan-windows-{arch}.exe"),
        "macos" => format!("sharelan-macos-{arch}"),
        _ => format!("sharelan-linux-{arch}"),
    }
}

/// Was this copy installed by winget? Those are updated by winget itself.
fn installed_by_winget() -> bool {
    std::env::var("WINGET_INSTALL_ROOT").is_ok()
        || std::env::current_exe()
            .map(|exe| exe.to_string_lossy().contains("WinGet"))
            .unwrap_or(false)
}

/// The TLS provider has to be installed once per process before rustls is used.
// The deprecation is only about post-quantum key exchange - GitHub's API is fine.
#[allow(deprecated)]
fn install_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn latest_release_tag() -> Result<String, String> {
    install_crypto_provider();
    let mut response = ureq::get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|err| format!("{err}"))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|err| format!("{err}"))?;
    let body: serde_json::Value = serde_json::from_str(&text).map_err(|err| format!("{err}"))?;
    body.get("tag_name")
        .and_then(|tag| tag.as_str())
        .map(|tag| tag.to_string())
        .ok_or_else(|| "GitHub release response has no tag_name".to_string())
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let mut response = ureq::get(url).call().map_err(|err| format!("{err}"))?;
    response
        .body_mut()
        .read_to_vec()
        .map_err(|err| format!("{err}"))
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    format!("{:x}", hasher.finalize())
}

/// The SHA256SUMS file lists `<hash>  <file name>` per line.
fn expected_hash(sums: &str, name: &str) -> Option<String> {
    for line in sums.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?;
        if file.trim_start_matches('*') == name {
            return Some(hash.to_string());
        }
    }
    None
}

/// Replace the running executable with the freshly downloaded one.
fn install(binary: &[u8]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|err| format!("{err}"))?;
    let dir = exe
        .parent()
        .ok_or("cannot work out the install directory")?;
    let staged: PathBuf = dir.join(format!(".sharelan-new-{}", std::process::id()));
    std::fs::write(&staged, binary).map_err(|err| format!("{err}"))?;

    // Windows won't let a running executable be deleted, but it can be renamed.
    let backup = exe.with_extension("old");
    let _ = std::fs::remove_file(&backup);
    std::fs::rename(&exe, &backup).map_err(|err| {
        let _ = std::fs::remove_file(&staged);
        format!("{err}")
    })?;
    if let Err(err) = std::fs::rename(&staged, &exe) {
        let _ = std::fs::rename(&backup, &exe);
        let _ = std::fs::remove_file(&staged);
        return Err(format!("{err}"));
    }
    let _ = std::fs::remove_file(&backup);
    Ok(())
}

pub fn update() -> i32 {
    if installed_by_winget() {
        println!("This copy was installed with winget. Run: winget upgrade sharelan");
        return 0;
    }
    let tag = match latest_release_tag() {
        Ok(tag) => tag,
        Err(err) => {
            eprintln!("Failed to fetch the latest release from GitHub: {err}");
            return 1;
        }
    };
    let current = installed_version();
    let latest = tag.trim_start_matches('v');
    if latest == current {
        println!("sharelan {current} is already the latest release.");
        return 0;
    }
    let name = asset_name();
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    println!("Updating sharelan {current} -> {tag} from GitHub…");

    let sums = match download(&format!("{base}/SHA256SUMS")) {
        Ok(sums) => sums,
        Err(err) => {
            eprintln!("{tag} does not ship a binary yet (no SHA256SUMS: {err}).");
            return 1;
        }
    };
    let sums = String::from_utf8_lossy(&sums).into_owned();
    let Some(expected) = expected_hash(&sums, &name) else {
        eprintln!("{name} is not listed in SHA256SUMS - refusing to install it.");
        return 1;
    };
    let binary = match download(&format!("{base}/{name}")) {
        Ok(binary) => binary,
        Err(err) => {
            eprintln!("Failed to download {name}: {err}");
            return 1;
        }
    };
    let actual = sha256_hex(&binary);
    if !actual.eq_ignore_ascii_case(&expected) {
        eprintln!("Checksum mismatch - the download was corrupted, nothing was changed.");
        return 1;
    }
    match install(&binary) {
        Ok(()) => {
            println!("Update complete. Check the version with sharelan --version.");
            0
        }
        Err(err) => {
            eprintln!("Update failed: {err}");
            1
        }
    }
}
