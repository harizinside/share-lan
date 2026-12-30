//! The resumable-ZIP engine.
//!
//! Below the size threshold the CRCs are precomputed and the exact byte layout is
//! planned up front, so a `Range` request into the middle of the ZIP reproduces
//! byte-for-byte what a full download would have produced at that offset.
//! Above the threshold it falls back to a streaming (non-resumable) ZIP.

use std::path::{Path, PathBuf};

use crate::state::{AppState, ZIP64_LIMIT};

const LOCAL_SIG: &[u8; 4] = b"PK\x03\x04";
const CENTRAL_SIG: &[u8; 4] = b"PK\x01\x02";
const EOCD_SIG: &[u8; 4] = b"PK\x05\x06";
const EOCD64_SIG: &[u8; 4] = b"PK\x06\x06";
const LOCATOR_SIG: &[u8; 4] = b"PK\x06\x07";

const FLAG_UTF8: u16 = 0x0800;
const CREATE_SYSTEM: u8 = if cfg!(windows) { 0 } else { 3 };

/// One piece of the planned ZIP: literal bytes, or a chunk of a file on disk.
#[derive(Debug, Clone)]
pub enum Segment {
    Bytes(Vec<u8>),
    File {
        path: PathBuf,
        size: u64,
        mtime: i64,
    },
}

impl Segment {
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> u64 {
        match self {
            Segment::Bytes(bytes) => bytes.len() as u64,
            Segment::File { size, .. } => *size,
        }
    }
}

#[derive(Debug, Clone)]
struct CentralEntry {
    name: String,
    flags: u16,
    crc: u32,
    size: u64,
    offset: u64,
    dostime: u16,
    dosdate: u16,
    mode: u32,
    extract_version: u16,
    create_version: u16,
}

#[derive(Debug, Clone)]
pub struct ZipPlan {
    pub segments: Vec<Segment>,
    /// The exact size of the finished ZIP - this is what makes `Range` possible.
    pub total: u64,
}

/// DOS date/time, the format ZIP headers use.
fn dos_time(timestamp: i64) -> (u16, u16) {
    use chrono::{Datelike, TimeZone, Timelike};
    let local = chrono::Local
        .timestamp_opt(timestamp, 0)
        .single()
        .unwrap_or_else(|| chrono::Local.timestamp_opt(0, 0).unwrap());
    // The DOS epoch starts in 1980 - anything older is clamped to it.
    let (year, month, day, hour, minute, second) = if local.year() < 1980 {
        (1980, 1, 1, 0, 0, 0)
    } else {
        (
            local.year(),
            local.month(),
            local.day(),
            local.hour(),
            local.minute(),
            local.second(),
        )
    };
    let date = (((year - 1980) as u16) << 9) | ((month as u16) << 5) | day as u16;
    let time = ((hour as u16) << 11) | ((minute as u16) << 5) | ((second as u16) / 2);
    (time, date)
}

/// The file mode bits stored in the ZIP's external attributes.
fn file_mode(meta: &std::fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0xFFFF
    }
    #[cfg(not(unix))]
    {
        if meta.permissions().readonly() {
            0o444
        } else {
            0o666
        }
    }
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// The local file header, including the ZIP64 extra field when it is needed.
fn local_header(entry: &CentralEntry, name: &[u8], zip64: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(30 + name.len() + 20);
    out.extend_from_slice(LOCAL_SIG);
    push_u16(&mut out, entry.extract_version);
    push_u16(&mut out, entry.flags);
    push_u16(&mut out, 0); // stored, not compressed
    push_u16(&mut out, entry.dostime);
    push_u16(&mut out, entry.dosdate);
    push_u32(&mut out, entry.crc);
    if zip64 {
        push_u32(&mut out, 0xFFFF_FFFF);
        push_u32(&mut out, 0xFFFF_FFFF);
    } else {
        push_u32(&mut out, entry.size as u32);
        push_u32(&mut out, entry.size as u32);
    }
    push_u16(&mut out, name.len() as u16);
    if zip64 {
        push_u16(&mut out, 20); // extra field length
    } else {
        push_u16(&mut out, 0);
    }
    out.extend_from_slice(name);
    if zip64 {
        push_u16(&mut out, 1); // extra field id: ZIP64
        push_u16(&mut out, 16); // extra field size
        push_u64(&mut out, entry.size);
        push_u64(&mut out, entry.size);
    }
    out
}

/// The central directory record for one file.
fn central_record(entry: &CentralEntry, name: &[u8]) -> Vec<u8> {
    let mut big: Vec<u64> = Vec::new();
    let mut file_size = entry.size;
    let mut comp_size = entry.size;
    let mut offset = entry.offset;
    if file_size > ZIP64_LIMIT || comp_size > ZIP64_LIMIT {
        big.push(file_size);
        big.push(comp_size);
        file_size = 0xFFFF_FFFF;
        comp_size = 0xFFFF_FFFF;
    }
    if offset > ZIP64_LIMIT {
        big.push(offset);
        offset = 0xFFFF_FFFF;
    }
    let mut extra = Vec::new();
    let has_big = !big.is_empty();
    if has_big {
        push_u16(&mut extra, 1);
        push_u16(&mut extra, 8 * big.len() as u16);
        for value in big {
            push_u64(&mut extra, value);
        }
    }
    let extract_version = entry.extract_version.max(if has_big { 45 } else { 20 });

    let mut out = Vec::with_capacity(46 + name.len() + extra.len());
    out.extend_from_slice(CENTRAL_SIG);
    out.push(entry.create_version as u8);
    out.push(CREATE_SYSTEM);
    out.push(extract_version as u8);
    out.push(0); // reserved
    push_u16(&mut out, entry.flags);
    push_u16(&mut out, 0); // stored
    push_u16(&mut out, entry.dostime);
    push_u16(&mut out, entry.dosdate);
    push_u32(&mut out, entry.crc);
    push_u32(&mut out, comp_size as u32);
    push_u32(&mut out, file_size as u32);
    push_u16(&mut out, name.len() as u16);
    push_u16(&mut out, extra.len() as u16);
    push_u16(&mut out, 0); // comment length
    push_u16(&mut out, 0); // disk number start
    push_u16(&mut out, 0); // internal attributes
    push_u32(&mut out, entry.mode << 16);
    push_u32(&mut out, offset as u32);
    out.extend_from_slice(name);
    out.extend_from_slice(&extra);
    out
}

/// The end-of-central-directory records (with the ZIP64 variants when needed).
fn end_record(count: usize, cd_size: u64, cd_offset: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut entries, mut size, mut offset) = (count as u64, cd_size, cd_offset);
    if count > 0xFFFF || cd_size > ZIP64_LIMIT || cd_offset > ZIP64_LIMIT {
        out.extend_from_slice(EOCD64_SIG);
        push_u64(&mut out, 44); // size of the rest of this record
        push_u16(&mut out, 45); // version made by
        push_u16(&mut out, 45); // version needed
        push_u32(&mut out, 0); // this disk
        push_u32(&mut out, 0); // disk with the central directory
        push_u64(&mut out, count as u64); // entries on this disk
        push_u64(&mut out, count as u64); // entries in total
        push_u64(&mut out, cd_size);
        push_u64(&mut out, cd_offset);

        out.extend_from_slice(LOCATOR_SIG);
        push_u32(&mut out, 0); // disk with the ZIP64 end record
        push_u64(&mut out, cd_offset + cd_size); // where that record starts
        push_u32(&mut out, 1); // total number of disks

        entries = entries.min(0xFFFF);
        size = size.min(ZIP64_LIMIT);
        offset = offset.min(ZIP64_LIMIT);
    }
    out.extend_from_slice(EOCD_SIG);
    push_u16(&mut out, 0); // this disk
    push_u16(&mut out, 0); // disk with the central directory
    push_u16(&mut out, entries as u16);
    push_u16(&mut out, entries as u16);
    push_u32(&mut out, size as u32);
    push_u32(&mut out, offset as u32);
    push_u16(&mut out, 0); // comment length
    out
}

/// Build the exact byte layout of the ZIP, and the total size it will have.
pub fn build_zip_plan(state: &AppState, entries: &[(PathBuf, String)]) -> std::io::Result<ZipPlan> {
    let mut segments: Vec<Segment> = Vec::new();
    let mut central: Vec<CentralEntry> = Vec::new();
    let mut offset: u64 = 0;

    for (path, arc) in entries {
        let meta = match std::fs::metadata(path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        let size = meta.len();
        let mtime = mtime_of(&meta);
        let (dostime, dosdate) = dos_time(mtime);
        let crc = crate::thumb::crc32_of(state, path)?;
        let name = arc.replace('\\', "/");
        let bytes = name.as_bytes();
        let flags = if name.is_ascii() { 0 } else { FLAG_UTF8 };
        let zip64 = size > ZIP64_LIMIT || offset > ZIP64_LIMIT;
        let entry = CentralEntry {
            name: name.clone(),
            flags,
            crc,
            size,
            offset,
            dostime,
            dosdate,
            mode: file_mode(&meta),
            extract_version: if zip64 { 45 } else { 20 },
            create_version: if zip64 { 45 } else { 20 },
        };
        let header = local_header(&entry, bytes, zip64);
        offset += header.len() as u64;
        segments.push(Segment::Bytes(header));
        segments.push(Segment::File {
            path: path.clone(),
            size,
            mtime,
        });
        offset += size;
        central.push(entry);
    }

    let cd_offset = offset;
    let mut cd = Vec::new();
    for entry in &central {
        cd.extend_from_slice(&central_record(entry, entry.name.as_bytes()));
    }
    let tail = {
        let mut tail = cd.clone();
        tail.extend_from_slice(&end_record(central.len(), cd.len() as u64, cd_offset));
        tail
    };
    segments.push(Segment::Bytes(tail.clone()));
    offset += tail.len() as u64;

    Ok(ZipPlan {
        segments,
        total: offset,
    })
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    match meta.modified() {
        Ok(time) => match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        },
        Err(_) => 0,
    }
}

/// Every file that goes into the ZIP, with the name it gets inside the archive.
pub fn zip_entries(state: &AppState, target: Option<&Path>) -> Vec<(PathBuf, String)> {
    match target {
        None => {
            let mut out = Vec::new();
            for (name, full) in state.read(|inner| inner.mounts.clone()) {
                out.extend(crate::mounts::walk_files(state, &full, &name));
            }
            out
        }
        Some(path) => crate::mounts::walk_files(state, path, ""),
    }
}

/// A local header for the streaming writer: the sizes aren't known yet, so they are
/// written afterwards in a data descriptor.
fn streaming_local_header(entry: &CentralEntry, name: &[u8], zip64: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(30 + name.len() + 20);
    out.extend_from_slice(LOCAL_SIG);
    push_u16(&mut out, if zip64 { 45 } else { 20 });
    push_u16(&mut out, entry.flags); // the sizes follow the data
    push_u16(&mut out, 0); // stored
    push_u16(&mut out, entry.dostime);
    push_u16(&mut out, entry.dosdate);
    push_u32(&mut out, 0); // crc, in the data descriptor
    push_u32(&mut out, if zip64 { 0xFFFF_FFFF } else { 0 });
    push_u32(&mut out, if zip64 { 0xFFFF_FFFF } else { 0 });
    push_u16(&mut out, name.len() as u16);
    push_u16(&mut out, if zip64 { 20 } else { 0 });
    out.extend_from_slice(name);
    if zip64 {
        push_u16(&mut out, 1);
        push_u16(&mut out, 16);
        push_u64(&mut out, entry.size);
        push_u64(&mut out, entry.size);
    }
    out
}

/// The data descriptor that follows a file whose CRC wasn't known when it started.
fn data_descriptor(crc: u32, size: u64, zip64: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(24);
    out.extend_from_slice(b"PK\x07\x08");
    push_u32(&mut out, crc);
    if zip64 {
        push_u64(&mut out, size);
        push_u64(&mut out, size);
    } else {
        push_u32(&mut out, size as u32);
        push_u32(&mut out, size as u32);
    }
    out
}

/// Write the ZIP without knowing its size upfront: each file's CRC is computed while
/// its bytes stream out, and the sizes follow in a data descriptor.
pub fn stream_zip(
    entries: Vec<(PathBuf, String)>,
) -> impl futures_core::Stream<Item = std::io::Result<axum::body::Bytes>> {
    use tokio::io::AsyncReadExt;

    async_stream::stream! {
        let entries = entries;
        let mut central: Vec<CentralEntry> = Vec::new();
        let mut offset: u64 = 0;
        for (path, arc) in entries {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let size = meta.len();
            let mtime = mtime_of(&meta);
            let (dostime, dosdate) = dos_time(mtime);
            let name = arc.replace('\\', "/");
            let bytes = name.as_bytes();
            // bit 3: the sizes and the CRC follow the data in a data descriptor.
            // The central directory has to say so too, or readers trust the zeroed
            // local header instead.
            let flags = (if name.is_ascii() { 0 } else { FLAG_UTF8 }) | 0x0008;
            let zip64 = size > ZIP64_LIMIT || offset > ZIP64_LIMIT;
            let mut entry = CentralEntry {
                name: name.clone(),
                flags,
                crc: 0,
                size,
                offset,
                dostime,
                dosdate,
                mode: file_mode(&meta),
                extract_version: if zip64 { 45 } else { 20 },
                create_version: if zip64 { 45 } else { 20 },
            };
            let header = streaming_local_header(&entry, bytes, zip64);
            offset += header.len() as u64;
            yield Ok(axum::body::Bytes::from(header));

            let mut file = match tokio::fs::File::open(path).await {
                Ok(file) => file,
                Err(err) => { yield Err(err); return; }
            };
            let mut hasher = crc32fast::Hasher::new();
            let mut buf = vec![0u8; crate::state::CHUNK];
            let mut written: u64 = 0;
            loop {
                let read = match file.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(err) => { yield Err(err); return; }
                };
                hasher.update(&buf[..read]);
                written += read as u64;
                yield Ok(axum::body::Bytes::copy_from_slice(&buf[..read]));
            }
            entry.crc = hasher.finalize();
            entry.size = written; // the file may have changed size since it was listed
            let descriptor = data_descriptor(entry.crc, written, zip64);
            yield Ok(axum::body::Bytes::from(descriptor.clone()));
            offset += written + descriptor.len() as u64;
            central.push(entry);
        }

        let cd_offset = offset;
        let mut cd = Vec::new();
        for entry in &central {
            cd.extend_from_slice(&central_record(entry, entry.name.as_bytes()));
        }
        let tail = {
            let mut tail = cd.clone();
            tail.extend_from_slice(&end_record(central.len(), cd.len() as u64, cd_offset));
            tail
        };
        yield Ok(axum::body::Bytes::from(tail));
    }
}

/// One piece of the ZIP that still has to be sent.
pub enum Step {
    Bytes(Vec<u8>),
    File {
        path: PathBuf,
        offset: u64,
        length: u64,
        size: u64,
        mtime: i64,
    },
}

pub fn plan_steps(plan: &ZipPlan, start: u64, end: u64) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut pos: u64 = 0;
    for segment in &plan.segments {
        let length = segment.len();
        let seg_start = pos;
        let seg_end = pos + length;
        pos = seg_end;
        if seg_end <= start {
            continue;
        }
        if seg_start >= end {
            break;
        }
        let lo = start.max(seg_start) - seg_start;
        let hi = end.min(seg_end) - seg_start;
        match segment {
            Segment::Bytes(bytes) => {
                steps.push(Step::Bytes(bytes[lo as usize..hi as usize].to_vec()))
            }
            Segment::File { path, size, mtime } => steps.push(Step::File {
                path: path.clone(),
                offset: lo,
                length: hi - lo,
                size: *size,
                mtime: *mtime,
            }),
        }
    }
    steps
}

/// The download name for the ZIP of this target.
pub fn zip_name(target: Option<&Path>) -> String {
    match target {
        None => "share.zip".to_string(),
        Some(path) => {
            let text = path.to_string_lossy();
            let trimmed = text.trim_end_matches(['/', '\\']);
            let base = Path::new(trimmed)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{base}.zip")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_time_clamps_to_the_dos_epoch() {
        let (_, date) = dos_time(0);
        assert_eq!((date >> 9) + 1980, 1980); // the year
        assert_eq!((date >> 5) & 0xF, 1); // January
        assert_eq!(date & 0x1F, 1); // the first
    }

    #[test]
    fn end_record_without_zip64_is_22_bytes() {
        assert_eq!(end_record(3, 100, 200).len(), 22);
    }

    #[test]
    fn end_record_with_zip64_adds_the_extra_records() {
        let out = end_record(70_000, 100, 200);
        assert_eq!(out.len(), 22 + 56 + 20);
        assert_eq!(&out[..4], EOCD64_SIG);
    }
}
