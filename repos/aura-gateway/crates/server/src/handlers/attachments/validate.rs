//! Request checks for the attachment endpoints: the upload id and name
//! in the path, the `kind` query, the media type and the body.

use axum::http::{header, HeaderMap};

use super::ApiError;

/// Largest image attachment: 3.75 MiB.
pub const IMAGE_MAX_BYTES: usize = 3_932_160;
/// Largest file attachment: 10 MiB.
pub const FILE_MAX_BYTES: usize = 10_485_760;

const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// What an attachment is, from `?kind=`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    File,
}

impl Kind {
    pub fn parse(kind: Option<&str>) -> Result<Self, ApiError> {
        match kind {
            Some("image") => Ok(Self::Image),
            Some("file") => Ok(Self::File),
            _ => Err(ApiError::bad_request(
                "Query parameter `kind` must be `image` or `file`",
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::File => "file",
        }
    }

    pub fn max_bytes(self) -> usize {
        match self {
            Self::Image => IMAGE_MAX_BYTES,
            Self::File => FILE_MAX_BYTES,
        }
    }
}

/// An upload id: 1 to 40 bytes of lowercase hex digits and `-`.
pub fn upload_id(id: &str) -> Result<(), ApiError> {
    let valid = (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c) || c == b'-');
    if valid {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "Invalid upload id: 1 to 40 characters of 0-9, a-f and -",
        ))
    }
}

/// An attachment name: 1 to 100 bytes, no control characters, none of
/// `<>:"/\|?*`, not starting or ending with `.` or whitespace.
pub fn name(name: &str) -> Result<(), ApiError> {
    let edge = |c: char| c == '.' || c.is_whitespace();
    let valid = (1..=100).contains(&name.len())
        && !name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        && !name.starts_with(edge)
        && !name.ends_with(edge);
    if valid {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "Invalid attachment name: 1 to 100 bytes, no control characters or <>:\"/\\|?*, \
             not starting or ending with a dot or whitespace",
        ))
    }
}

/// The request's media type (`type/subtype`, lowercased, parameters
/// dropped).
pub fn media_type(headers: &HeaderMap) -> Result<String, ApiError> {
    let invalid = || ApiError::unsupported("Content-Type must be a media type like type/subtype");
    let value = headers
        .get(header::CONTENT_TYPE)
        .ok_or_else(|| ApiError::unsupported("Content-Type header is required"))?
        .to_str()
        .map_err(|_| invalid())?;
    let essence = value.split(';').next().unwrap_or_default().trim();
    let token = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&c))
    };
    match essence.split_once('/') {
        Some((kind, subtype)) if essence.len() <= 127 && token(kind) && token(subtype) => {
            Ok(essence.to_ascii_lowercase())
        }
        _ => Err(invalid()),
    }
}

/// Checks the body against `kind`: not empty, within the kind's limit,
/// and for an image, an image media type and image bytes.
pub fn content(kind: Kind, media_type: &str, body: &[u8]) -> Result<(), ApiError> {
    if body.is_empty() {
        return Err(ApiError::bad_request("The attachment is empty"));
    }
    if body.len() > kind.max_bytes() {
        return Err(ApiError::too_large(kind));
    }
    if kind == Kind::Image {
        if !IMAGE_TYPES.contains(&media_type) {
            return Err(ApiError::unsupported(
                "An image must be image/png, image/jpeg, image/gif or image/webp",
            ));
        }
        if !is_image(body) {
            return Err(ApiError::unsupported(
                "The image's bytes are not PNG, JPEG, GIF or WebP",
            ));
        }
    }
    Ok(())
}

/// Whether `bytes` start like a PNG, JPEG, GIF or WebP file.
pub fn is_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP")
}
