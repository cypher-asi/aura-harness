//! Checking an archive before it is uploaded: Render takes a ZIP of the
//! scene and its assets, or an Octane ORBX.
//!
//! The ZIP's central directory is read here, ZIP64 included, with every
//! read bounded, so no `zip` dependency is added and a hostile archive
//! can't make it read more than [`MAX_DIRECTORY_BYTES`]. Only names are
//! read; nothing is extracted.

use super::super::api::Renderer;
use super::limits::{TransferLimits, GB, RENDER_MAX_UPLOAD_BYTES};
use super::plan::ArchiveKind;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Largest central directory read, in bytes.
pub const MAX_DIRECTORY_BYTES: u64 = 64 * 1024 * 1024;

/// Most entries read from a central directory.
const MAX_ENTRIES: u64 = 1_000_000;

/// End of central directory record, without its comment.
const EOCD_LEN: u64 = 22;
const EOCD_BYTES: usize = 22;
/// The longest comment a ZIP may end with.
const MAX_COMMENT: u64 = 0xFFFF;
const EOCD_SIG: u32 = 0x0605_4b50;
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4b50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;
const ENTRY_SIG: u32 = 0x0201_4b50;
const ENTRY_LEN: usize = 46;

/// What a checked archive is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Archive {
    /// Its size in bytes
    pub size: u64,
    /// ZIP or ORBX
    pub kind: ArchiveKind,
    /// The renderer it is for: given, or inferred from the scene file
    pub renderer: Renderer,
}

/// Check `path` for upload: its size against `limits` and Render's
/// 100 GB, its type, and that it holds the scene file its renderer
/// needs at the top level (a Cycles ZIP a `.blend`, Octane an `.orbx`,
/// Redshift a `.c4d`). Blocking IO.
///
/// # Errors
/// Why it can't be uploaded, for the agent to fix.
pub fn inspect(
    path: &Path,
    renderer: Option<Renderer>,
    limits: &TransferLimits,
) -> Result<Archive, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("can't read it: {e}"))?
        .len();
    check_size(size, limits)?;
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("orbx") => inspect_orbx(size, renderer),
        Some("zip") => {
            let names = zip_names(path, size)?;
            let renderer = scene_renderer(&names, renderer)?;
            Ok(Archive {
                size,
                kind: ArchiveKind::Zip,
                renderer,
            })
        }
        _ => Err("Render takes a .zip or an .orbx".to_string()),
    }
}

fn check_size(size: u64, limits: &TransferLimits) -> Result<(), String> {
    if size == 0 {
        return Err("it is empty".to_string());
    }
    let limit = limits.max_upload_bytes.min(RENDER_MAX_UPLOAD_BYTES);
    if size > limit {
        return Err(format!(
            "it is {} and uploads are limited to {} (max_upload_gb; Render allows 100 GB). A \
             scene this large is usually a packing mistake",
            gb(size),
            gb(limit)
        ));
    }
    Ok(())
}

fn gb(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)] // shown to two places only
    let gb = bytes as f64 / GB as f64;
    format!("{gb:.2} GB")
}

fn inspect_orbx(size: u64, renderer: Option<Renderer>) -> Result<Archive, String> {
    match renderer {
        None | Some(Renderer::Octane) => Ok(Archive {
            size,
            kind: ArchiveKind::Orbx,
            renderer: Renderer::Octane,
        }),
        Some(other) => Err(format!(
            "an .orbx is an Octane package, not a {} scene",
            name(other)
        )),
    }
}

const fn name(renderer: Renderer) -> &'static str {
    match renderer {
        Renderer::Cycles => "Cycles",
        Renderer::Octane => "Octane",
        Renderer::Redshift => "Redshift",
    }
}

const fn scene_extension(renderer: Renderer) -> &'static str {
    match renderer {
        Renderer::Cycles => "blend",
        Renderer::Octane => "orbx",
        Renderer::Redshift => "c4d",
    }
}

/// The renderer whose scene file `names` holds at the top level: the
/// one given, which must be there, or the only kind found.
fn scene_renderer(names: &[String], given: Option<Renderer>) -> Result<Renderer, String> {
    let top_level_has = |renderer: Renderer| {
        let wanted = format!(".{}", scene_extension(renderer));
        names.iter().any(|name| {
            let name = name.trim_start_matches("./");
            !name.contains(['/', '\\']) && name.to_ascii_lowercase().ends_with(&wanted)
        })
    };
    if let Some(renderer) = given {
        if top_level_has(renderer) {
            return Ok(renderer);
        }
        return Err(format!(
            "a {} ZIP must hold a .{} at its top level, not in a folder; pack the scene \
             (batch-renders skill) and zip it again",
            name(renderer),
            scene_extension(renderer)
        ));
    }
    let found: Vec<Renderer> = [Renderer::Cycles, Renderer::Octane, Renderer::Redshift]
        .into_iter()
        .filter(|r| top_level_has(*r))
        .collect();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(
            "the ZIP holds no .blend, .orbx or .c4d at its top level; pack the scene \
             (batch-renders skill) and zip it again"
                .to_string(),
        ),
        _ => Err(
            "the ZIP holds scene files of several renderers; say which with `renderer`".to_string(),
        ),
    }
}

/// Every entry name in the ZIP at `path`, `size` bytes long.
fn zip_names(path: &Path, size: u64) -> Result<Vec<String>, String> {
    let mut file = File::open(path).map_err(|e| format!("can't open it: {e}"))?;
    let directory = find_directory(&mut file, size)?;
    if directory.len > MAX_DIRECTORY_BYTES || directory.entries > MAX_ENTRIES {
        return Err("its file list is too large to check".to_string());
    }
    if directory.offset.saturating_add(directory.len) > size {
        return Err(not_a_zip());
    }
    file.seek(SeekFrom::Start(directory.offset))
        .map_err(|e| format!("can't read it: {e}"))?;
    let mut bytes = vec![0u8; usize::try_from(directory.len).map_err(|_| not_a_zip())?];
    file.read_exact(&mut bytes)
        .map_err(|e| format!("can't read it: {e}"))?;
    parse_entries(&bytes, directory.entries)
}

fn not_a_zip() -> String {
    "it isn't a readable ZIP".to_string()
}

/// Where the central directory is and how many entries it has.
struct Directory {
    offset: u64,
    len: u64,
    entries: u64,
}

fn find_directory(file: &mut File, size: u64) -> Result<Directory, String> {
    if size < EOCD_LEN {
        return Err(not_a_zip());
    }
    let tail_len = size.min(EOCD_LEN + MAX_COMMENT);
    let tail_start = size - tail_len;
    let tail = read_at(file, tail_start, tail_len)?;
    let at = (0..=tail.len().saturating_sub(EOCD_BYTES))
        .rev()
        .find(|&i| u32_at(&tail, i) == Some(EOCD_SIG))
        .ok_or_else(not_a_zip)?;
    let entries = u64::from(u16_at(&tail, at + 10).ok_or_else(not_a_zip)?);
    let len = u64::from(u32_at(&tail, at + 12).ok_or_else(not_a_zip)?);
    let offset = u64::from(u32_at(&tail, at + 16).ok_or_else(not_a_zip)?);
    let is_zip64 = entries == 0xFFFF || len == 0xFFFF_FFFF || offset == 0xFFFF_FFFF;
    if !is_zip64 {
        return Ok(Directory {
            offset,
            len,
            entries,
        });
    }
    let eocd_at = tail_start + at as u64;
    zip64_directory(file, eocd_at)
}

fn zip64_directory(file: &mut File, eocd_at: u64) -> Result<Directory, String> {
    let locator_at = eocd_at.checked_sub(20).ok_or_else(not_a_zip)?;
    let locator = read_at(file, locator_at, 20)?;
    if u32_at(&locator, 0) != Some(ZIP64_LOCATOR_SIG) {
        return Err(not_a_zip());
    }
    let record_at = u64_at(&locator, 8).ok_or_else(not_a_zip)?;
    if record_at >= locator_at {
        return Err(not_a_zip());
    }
    let record = read_at(file, record_at, 56)?;
    if u32_at(&record, 0) != Some(ZIP64_EOCD_SIG) {
        return Err(not_a_zip());
    }
    Ok(Directory {
        entries: u64_at(&record, 32).ok_or_else(not_a_zip)?,
        len: u64_at(&record, 40).ok_or_else(not_a_zip)?,
        offset: u64_at(&record, 48).ok_or_else(not_a_zip)?,
    })
}

fn parse_entries(bytes: &[u8], entries: u64) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut at = 0usize;
    for _ in 0..entries {
        if u32_at(bytes, at) != Some(ENTRY_SIG) {
            return Err(not_a_zip());
        }
        let name_len = usize::from(u16_at(bytes, at + 28).ok_or_else(not_a_zip)?);
        let extra_len = usize::from(u16_at(bytes, at + 30).ok_or_else(not_a_zip)?);
        let comment_len = usize::from(u16_at(bytes, at + 32).ok_or_else(not_a_zip)?);
        let name_start = at + ENTRY_LEN;
        let name = bytes
            .get(name_start..name_start + name_len)
            .ok_or_else(not_a_zip)?;
        names.push(String::from_utf8_lossy(name).into_owned());
        at = name_start + name_len + extra_len + comment_len;
    }
    Ok(names)
}

fn read_at(file: &mut File, offset: u64, len: u64) -> Result<Vec<u8>, String> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("can't read it: {e}"))?;
    let mut bytes = vec![0u8; usize::try_from(len).map_err(|_| not_a_zip())?];
    file.read_exact(&mut bytes).map_err(|_| not_a_zip())?;
    Ok(bytes)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let raw: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(raw))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let raw: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(raw))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let raw: [u8; 8] = bytes.get(at..at + 8)?.try_into().ok()?;
    Some(u64::from_le_bytes(raw))
}

#[doc(hidden)]
pub mod testing;

#[cfg(test)]
mod tests;
