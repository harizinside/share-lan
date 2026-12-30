//! `sharelan update` - replace this binary with the newest GitHub release.

use std::path::PathBuf;

use sha2::{Digest, Sha256};

const REPO: &str = "harizinside/share-lan";
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/harizinside/share-lan/releases/latest";

const DOWNLOAD_MAX: u64 = 200 << 20;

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
        .with_config()
        .limit(DOWNLOAD_MAX) // the default limit is 10 MB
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

/// `v1.2.3` or `1.2.3-rc.1` -> something that can be compared. A pre-release sorts before
/// the final release with the same number.
fn parse_version(text: &str) -> Option<(u64, u64, u64, bool, u64)> {
    let text = text.trim().trim_start_matches('v');
    let (numbers, pre) = match text.split_once('-') {
        Some((numbers, pre)) => (numbers, Some(pre)),
        None => (text, None),
    };
    let mut parts = numbers.split('.').map(|part| part.parse::<u64>().ok());
    let (major, minor, patch) = (parts.next()??, parts.next()??, parts.next()??);
    let pre_number = pre
        .and_then(|pre| pre.rsplit('.').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    Some((major, minor, patch, pre.is_none(), pre_number))
}

/// Never "update" to an older release.
fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// Replace the running executable with the freshly downloaded one.
fn install(binary: &[u8]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|err| format!("{err}"))?;
    // The installer puts a symlink on PATH - replace the binary, not the link.
    install_to(&crate::mounts::realpath(&exe), binary)
}

fn install_to(exe: &std::path::Path, binary: &[u8]) -> Result<(), String> {
    let dir = exe
        .parent()
        .ok_or("cannot work out the install directory")?;
    let staged: PathBuf = dir.join(format!(".sharelan-new-{}", std::process::id()));
    let written = std::fs::write(&staged, binary).and_then(|()| make_executable(&staged));
    if let Err(err) = written {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("{err}"));
    }

    // Windows won't let a running executable be deleted, but it can be renamed.
    let backup = exe.with_extension("old");
    let _ = std::fs::remove_file(&backup);
    std::fs::rename(exe, &backup).map_err(|err| {
        let _ = std::fs::remove_file(&staged);
        format!("{err}")
    })?;
    if let Err(err) = std::fs::rename(&staged, exe) {
        let _ = std::fs::rename(&backup, exe);
        let _ = std::fs::remove_file(&staged);
        return Err(format!("{err}"));
    }
    let _ = std::fs::remove_file(&backup);
    Ok(())
}

#[cfg(unix)]
fn make_executable(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

pub fn update() -> i32 {
    if installed_by_winget() {
        println!("This copy was installed with winget. Run: winget upgrade harizinside.ShareLan");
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
    if !is_newer(&tag, &current) {
        println!("sharelan {current} is up to date (latest release: {tag}).");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_counts_as_an_update() {
        assert!(is_newer("v0.1.1", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("v0.1.0", "0.1.0-rc.2"));
        assert!(is_newer("v0.1.0-rc.10", "0.1.0-rc.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.4", "0.1.0"));
        assert!(!is_newer("v0.1.0-rc.1", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
    }

    #[test]
    fn the_hash_is_found_by_exact_file_name() {
        let sums = "aa  sharelan-linux-x86_64\nbb *sharelan-windows-x86_64.exe\n";
        assert_eq!(
            expected_hash(sums, "sharelan-windows-x86_64.exe").as_deref(),
            Some("bb")
        );
        assert_eq!(expected_hash(sums, "sharelan-linux"), None);
    }

    #[test]
    fn installing_replaces_the_binary_and_keeps_it_runnable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("sharelan");
        std::fs::write(&exe, "old").unwrap();
        install_to(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&exe).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }
}
