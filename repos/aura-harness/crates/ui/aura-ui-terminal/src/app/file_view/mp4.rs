//! The duration and frame size of an MP4 or QuickTime file, from its
//! `moov` box.
//!
//! The top-level boxes are walked header to header, seeking past each,
//! so the media data (`mdat`) is never read, wherever `moov` sits: a
//! generated clip often has it at the end. Only `moov` is read, and only
//! when it is at most [`MAX_MOOV_BYTES`]; anything malformed gives
//! `None`, never a panic.

use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;

/// Largest `moov` box read; real ones are kilobytes to a few hundred.
const MAX_MOOV_BYTES: u64 = 8 * 1024 * 1024;

/// Most top-level boxes looked at before giving up on finding `moov`.
const MAX_TOP_BOXES: usize = 64;

/// What `moov` says of a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Mp4Info {
    /// Width and height of its first video track
    pub(super) frame: Option<(u32, u32)>,
    /// How long it plays
    pub(super) duration: Option<Duration>,
}

/// What the `moov` box of `reader`, `len` bytes long, says.
pub(super) fn probe<R: Read + Seek>(reader: &mut R, len: u64) -> Option<Mp4Info> {
    let mut at = 0u64;
    for _ in 0..MAX_TOP_BOXES {
        let (kind, header, size) = top_header(reader, at, len)?;
        if &kind == b"moov" {
            let body = size - header;
            if body > MAX_MOOV_BYTES {
                return None;
            }
            let mut moov = Vec::new();
            reader.take(body).read_to_end(&mut moov).ok()?;
            return (moov.len() as u64 == body).then(|| parse_moov(&moov));
        }
        at = at.checked_add(size)?;
        if at >= len {
            return None;
        }
    }
    None
}

/// The type, header length and whole size of the top-level box at `at`,
/// leaving `reader` at its body. `None` when it runs past `len`.
fn top_header<R: Read + Seek>(reader: &mut R, at: u64, len: u64) -> Option<([u8; 4], u64, u64)> {
    reader.seek(SeekFrom::Start(at)).ok()?;
    let mut head = [0u8; 8];
    reader.read_exact(&mut head).ok()?;
    let (size, kind) = split_header(&head)?;
    let (header, size) = match size {
        0 => (8, len - at),
        1 => {
            let mut large = [0u8; 8];
            reader.read_exact(&mut large).ok()?;
            (16, u64::from_be_bytes(large))
        }
        size => (8, u64::from(size)),
    };
    (size >= header && at.checked_add(size)? <= len).then_some((kind, header, size))
}

/// A box header's 32-bit size and type.
fn split_header(head: &[u8]) -> Option<(u32, [u8; 4])> {
    let size = u32::from_be_bytes(head.get(0..4)?.try_into().ok()?);
    let kind = head.get(4..8)?.try_into().ok()?;
    Some((size, kind))
}

/// The child boxes of `body`, each its type and content.
fn children(body: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut rest = body;
    std::iter::from_fn(move || {
        let (size, kind) = split_header(rest)?;
        let (header, size) = match size {
            0 => (8, rest.len()),
            1 => {
                let large = u64::from_be_bytes(rest.get(8..16)?.try_into().ok()?);
                (16, usize::try_from(large).ok()?)
            }
            size => (8, usize::try_from(size).ok()?),
        };
        let content = rest.get(header..size)?;
        rest = rest.get(size..)?;
        Some((kind, content))
    })
}

/// The duration from `mvhd` and the frame of the first track with one.
fn parse_moov(moov: &[u8]) -> Mp4Info {
    let mut info = Mp4Info::default();
    for (kind, content) in children(moov) {
        match &kind {
            b"mvhd" if info.duration.is_none() => info.duration = movie_duration(content),
            b"trak" if info.frame.is_none() => {
                info.frame = children(content)
                    .find(|(kind, _)| kind == b"tkhd")
                    .and_then(|(_, tkhd)| track_frame(tkhd));
            }
            _ => {}
        }
    }
    info
}

/// The duration a `mvhd` box gives: its duration over its timescale.
fn movie_duration(mvhd: &[u8]) -> Option<Duration> {
    let (timescale, duration) = match mvhd.first()? {
        0 => (be_u32(mvhd, 12)?, u64::from(be_u32(mvhd, 16)?)),
        1 => (be_u32(mvhd, 20)?, be_u64(mvhd, 24)?),
        _ => return None,
    };
    // All ones means the duration is unknown.
    let unknown = duration == u64::from(u32::MAX) || duration == u64::MAX;
    if timescale == 0 || unknown {
        return None;
    }
    let millis = u128::from(duration) * 1000 / u128::from(timescale);
    Some(Duration::from_millis(u64::try_from(millis).ok()?))
}

/// The width and height a `tkhd` box gives, `None` for a track without
/// a picture (sound).
fn track_frame(tkhd: &[u8]) -> Option<(u32, u32)> {
    let at = match tkhd.first()? {
        0 => 76,
        1 => 88,
        _ => return None,
    };
    // 16.16 fixed point; the fraction is dropped.
    let width = be_u32(tkhd, at)? >> 16;
    let height = be_u32(tkhd, at + 4)? >> 16;
    (width > 0 && height > 0).then_some((width, height))
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}
