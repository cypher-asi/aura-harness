//! Making a file name someone sent safe to write: one plain component,
//! never hidden, never a device name, and of bounded length.

/// Longest sanitized name, in bytes.
pub const MAX_NAME_BYTES: usize = 100;

/// Longest extension (with its dot) kept when a long name is cut.
const MAX_EXTENSION_BYTES: usize = 20;

/// Name given when nothing usable is left.
const FALLBACK_NAME: &str = "file";

/// Characters Windows, macOS or Linux refuse or treat specially.
const FORBIDDEN: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Device names Windows reserves whatever their extension.
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// `name` as one plain file name, safe to join to a folder.
///
/// Keeps only the last component (split on `/` and `\`), replaces control
/// characters and `<>:"/\|?*` with `_`, trims leading and trailing dots
/// and blanks (so never `.`, `..` or hidden), prefixes Windows device
/// names with `_`, and cuts it to [`MAX_NAME_BYTES`] keeping a short
/// extension. A name left empty becomes `file`.
#[must_use]
pub fn sanitize_file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let replaced: String = last
        .chars()
        .map(|c| {
            if c.is_control() || FORBIDDEN.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = trim_dots(&replaced);
    if trimmed.is_empty() {
        return FALLBACK_NAME.to_string();
    }
    let stem = trimmed.split('.').next().unwrap_or_default();
    let named = if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem.trim())) {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    };
    cut(&named)
}

/// Whether `name` is already what [`sanitize_file_name`] makes of it.
#[must_use]
pub fn is_sanitized(name: &str) -> bool {
    sanitize_file_name(name) == name
}

/// `names` with repeats (ignoring case, as macOS and Windows do) renamed
/// `name (2).ext`, `name (3).ext` and so on, in order.
#[must_use]
pub fn dedupe_names(names: &[String]) -> Vec<String> {
    let mut taken: Vec<String> = Vec::with_capacity(names.len());
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let mut candidate = name.clone();
        let mut n = 2;
        while taken.iter().any(|t| t.eq_ignore_ascii_case(&candidate)) {
            candidate = numbered(name, n);
            n += 1;
        }
        taken.push(candidate.clone());
        out.push(candidate);
    }
    out
}

/// `stem (n).ext` for `name`.
fn numbered(name: &str, n: usize) -> String {
    match name.rfind('.') {
        Some(dot) if dot > 0 => format!("{} ({n}){}", &name[..dot], &name[dot..]),
        _ => format!("{name} ({n})"),
    }
}

/// `text` without leading and trailing dots and blanks.
fn trim_dots(text: &str) -> &str {
    text.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// `name` cut to [`MAX_NAME_BYTES`] on a char boundary, keeping its
/// extension when it is short.
fn cut(name: &str) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name.to_string();
    }
    let extension = name
        .rfind('.')
        .map(|dot| &name[dot..])
        .filter(|ext| ext.len() <= MAX_EXTENSION_BYTES)
        .unwrap_or_default();
    let stem = &name[..name.len() - extension.len()];
    let stem = floor_boundary(stem, MAX_NAME_BYTES - extension.len());
    let stem = trim_dots(stem);
    if stem.is_empty() {
        return FALLBACK_NAME.to_string();
    }
    format!("{stem}{extension}")
}

/// The longest prefix of `text` of at most `max` bytes that ends on a
/// char boundary.
fn floor_boundary(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
