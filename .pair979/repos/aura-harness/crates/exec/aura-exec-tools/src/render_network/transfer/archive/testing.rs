//! A tiny ZIP writer for tests here and in the integration's crate:
//! stored entries, no compression, no CRC. Enough for [`super::inspect`],
//! which reads only names. Hidden from docs.

/// A ZIP holding `entries` (name, bytes); with `zip64`, its end records
/// are the ZIP64 ones, as large archives write them.
#[must_use]
pub fn zip_bytes(entries: &[(&str, &[u8])], zip64: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for (name, data) in entries {
        let offset = len32(out.len());
        let (name_len, data_len) = (len16(name.len()), len32(data.len()));
        // Local file header.
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&0u32.to_le_bytes()); // crc
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        // Its central directory entry.
        directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        directory.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        directory.extend_from_slice(&0u32.to_le_bytes()); // crc
        directory.extend_from_slice(&data_len.to_le_bytes());
        directory.extend_from_slice(&data_len.to_le_bytes());
        directory.extend_from_slice(&name_len.to_le_bytes());
        directory.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }
    let directory_at = out.len() as u64;
    let directory_len = directory.len() as u64;
    out.extend_from_slice(&directory);
    let count = entries.len() as u64;
    if zip64 {
        zip64_end(&mut out, count, directory_len, directory_at);
    } else {
        end_record(
            &mut out,
            len16(entries.len()),
            len32(directory.len()),
            len32(usize::try_from(directory_at).unwrap_or(usize::MAX)),
        );
    }
    out
}

/// The ZIP64 end record and its locator, then the classic end record
/// saying "see ZIP64".
fn zip64_end(out: &mut Vec<u8>, count: u64, directory_len: u64, directory_at: u64) {
    let record_at = out.len() as u64;
    out.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
    out.extend_from_slice(&44u64.to_le_bytes());
    out.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&directory_len.to_le_bytes());
    out.extend_from_slice(&directory_at.to_le_bytes());
    out.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&record_at.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    end_record(out, 0xFFFF, 0xFFFF_FFFF, 0xFFFF_FFFF);
}

fn end_record(out: &mut Vec<u8>, count: u16, len: u32, offset: u32) {
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
}

fn len16(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

fn len32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
