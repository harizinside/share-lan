//! Checksums and in-memory image thumbnails.
//!
//! AVIF is deliberately not decoded - it would need a native library - so those
//! images fall back to the file icon in the UI, exactly like the Python version
//! did when the decoder was missing.

use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::state::{AppState, FileKey, CHUNK, IMAGE_EXT, THUMB_CACHE_MAX};

/// SVGs larger than this aren't sent as a thumbnail.
const SVG_THUMB_MAX: u64 = 256 * 1024;

/// The cache key for a file: its path plus the size and mtime it had when cached.
pub fn file_key(path: &Path) -> std::io::Result<FileKey> {
    let meta = std::fs::metadata(path)?;
    let mtime = match meta.modified() {
        Ok(time) => match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        },
        Err(_) => 0,
    };
    Ok(FileKey {
        path: path.to_path_buf(),
        size: meta.len(),
        mtime,
    })
}

pub fn crc32_of(state: &AppState, path: &Path) -> std::io::Result<u32> {
    let key = file_key(path)?;
    if let Some(hit) = state
        .caches
        .crc
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return Ok(*hit);
    }
    let mut file = std::fs::File::open(path)?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let crc = hasher.finalize();
    state
        .caches
        .crc
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, crc);
    Ok(crc)
}

pub fn sha256_of(state: &AppState, path: &Path) -> std::io::Result<String> {
    let key = file_key(path)?;
    if let Some(hit) = state
        .caches
        .hash
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return Ok(hit.clone());
    }
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = format!("{:x}", hasher.finalize());
    state
        .caches
        .hash
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, digest.clone());
    Ok(digest)
}

/// A small preview of an image. `None` when there can't be one - the UI falls back to an icon.
pub fn make_thumb(state: &AppState, path: &Path, box_size: u32) -> Option<(Vec<u8>, &'static str)> {
    let ext = crate::mounts::extension_of(&path.file_name()?.to_string_lossy());
    if !IMAGE_EXT.contains(&ext.as_str()) {
        return None;
    }
    let key = file_key(path).ok()?;
    if let Some(hit) = state
        .caches
        .thumb
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return Some(hit.clone());
    }
    let result = if ext == ".svg" {
        svg_thumb(path)
    } else {
        image_thumb(path, box_size)
    };
    let (data, ctype) = result?;
    let mut cache = state.caches.thumb.lock().unwrap_or_else(|e| e.into_inner());
    if !cache.contains_key(&key) && cache.len() >= THUMB_CACHE_MAX {
        if let Some(oldest) = cache.keys().next().cloned() {
            cache.remove(&oldest);
        }
    }
    cache.insert(key, (data.clone(), ctype));
    Some((data, ctype))
}

/// The SVG itself becomes the thumbnail - the browser renders it natively in an `<img>`.
fn svg_thumb(path: &Path) -> Option<(Vec<u8>, &'static str)> {
    if std::fs::metadata(path).ok()?.len() > SVG_THUMB_MAX {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    if !data.windows(4).any(|w| w == b"<svg") {
        return None;
    }
    Some((data, "image/svg+xml"))
}

fn image_thumb(path: &Path, box_size: u32) -> Option<(Vec<u8>, &'static str)> {
    let image = image::open(path).ok()?;
    let oriented = apply_exif_orientation(path, image);
    let thumb = oriented.thumbnail(box_size, box_size);
    let rgb = thumb.to_rgb8();
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    encoder.encode_image(&rgb).ok()?;
    Some((out, "image/jpeg"))
}

/// Photos taken with a phone usually carry an orientation flag - without this the
/// thumbnail would be sideways.
fn apply_exif_orientation(path: &Path, image: image::DynamicImage) -> image::DynamicImage {
    let Ok(data) = std::fs::read(path) else {
        return image;
    };
    let Ok(exif) = exif::Reader::new().read_raw(data) else {
        return image;
    };
    let Some(field) = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY) else {
        return image;
    };
    let Some(orientation) = field.value.get_uint(0) else {
        return image;
    };
    use image::imageops;
    match orientation {
        2 => image::DynamicImage::ImageRgb8(imageops::flip_horizontal(&image.to_rgb8())),
        3 => image::DynamicImage::ImageRgb8(imageops::rotate180(&image.to_rgb8())),
        4 => image::DynamicImage::ImageRgb8(imageops::flip_vertical(&image.to_rgb8())),
        5 => {
            let flipped = imageops::flip_horizontal(&image.to_rgb8());
            image::DynamicImage::ImageRgb8(imageops::rotate270(&flipped))
        }
        6 => image::DynamicImage::ImageRgb8(imageops::rotate90(&image.to_rgb8())),
        7 => {
            let flipped = imageops::flip_vertical(&image.to_rgb8());
            image::DynamicImage::ImageRgb8(imageops::rotate90(&flipped))
        }
        8 => image::DynamicImage::ImageRgb8(imageops::rotate270(&image.to_rgb8())),
        _ => image,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_known_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.bin");
        let payload: Vec<u8> = (0..=255u8).collect();
        std::fs::write(&path, &payload).unwrap();
        let state = AppState::new(crate::state::Config {
            paths: vec![],
            port: 0,
            host: "127.0.0.1".into(),
            ip: None,
            code: None,
            code_len: 4,
            max_upload: 0,
            read_only: false,
            hidden: false,
            no_qr: true,
            zip_resume_limit: 0,
            no_caffeinate: true,
        });
        let crc = crc32_of(&state, &path).unwrap();
        assert_eq!(crc, crc32fast::hash(&payload));
    }
}
