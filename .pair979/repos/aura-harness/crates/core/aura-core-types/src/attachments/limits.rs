//! The size and count limits of one message's attachments.

use super::{
    format_size, AttachmentKind, MAX_ATTACHMENTS, MAX_FILE_BYTES, MAX_IMAGES, MAX_IMAGE_BYTES,
    MAX_TOTAL_BYTES,
};

/// One attachment as the limits see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachmentSize<'a> {
    /// Image or file
    pub kind: AttachmentKind,
    /// Its name, for the error
    pub name: &'a str,
    /// Its size in bytes
    pub bytes: u64,
}

/// Why a message's attachments break a limit. Each message names the file
/// and the limit, to be shown to the user as is.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AttachmentLimitError {
    /// More than [`MAX_ATTACHMENTS`]
    #[error("A message holds at most {max} attachments")]
    TooMany {
        /// The limit
        max: usize,
    },
    /// More than [`MAX_IMAGES`] images
    #[error("A message holds at most {max} images")]
    TooManyImages {
        /// The limit
        max: usize,
    },
    /// An image over [`MAX_IMAGE_BYTES`]
    #[error("{name} is {}; the limit for an image is {}", format_size(*bytes), format_size(*max))]
    ImageTooLarge {
        /// The image
        name: String,
        /// Its size
        bytes: u64,
        /// The limit
        max: u64,
    },
    /// A file over [`MAX_FILE_BYTES`]
    #[error("{name} is {}; the limit for a file is {}", format_size(*bytes), format_size(*max))]
    FileTooLarge {
        /// The file
        name: String,
        /// Its size
        bytes: u64,
        /// The limit
        max: u64,
    },
    /// All of them over [`MAX_TOTAL_BYTES`]
    #[error(
        "Attachments come to {} with {name}; a message holds at most {}",
        format_size(*bytes),
        format_size(*max)
    )]
    TotalTooLarge {
        /// The attachment that went over
        name: String,
        /// The total with it
        bytes: u64,
        /// The limit
        max: u64,
    },
}

/// Check one message's attachments against every limit, in order.
///
/// # Errors
/// The first limit broken, naming the attachment that broke it.
pub fn check_limits(items: &[AttachmentSize<'_>]) -> Result<(), AttachmentLimitError> {
    if items.len() > MAX_ATTACHMENTS {
        return Err(AttachmentLimitError::TooMany {
            max: MAX_ATTACHMENTS,
        });
    }
    let images = items
        .iter()
        .filter(|i| i.kind == AttachmentKind::Image)
        .count();
    if images > MAX_IMAGES {
        return Err(AttachmentLimitError::TooManyImages { max: MAX_IMAGES });
    }
    let mut total: u64 = 0;
    for item in items {
        check_one(item)?;
        total = total.saturating_add(item.bytes);
        if total > MAX_TOTAL_BYTES {
            return Err(AttachmentLimitError::TotalTooLarge {
                name: item.name.to_string(),
                bytes: total,
                max: MAX_TOTAL_BYTES,
            });
        }
    }
    Ok(())
}

/// The size limit of one attachment.
fn check_one(item: &AttachmentSize<'_>) -> Result<(), AttachmentLimitError> {
    match item.kind {
        AttachmentKind::Image if item.bytes > MAX_IMAGE_BYTES => {
            Err(AttachmentLimitError::ImageTooLarge {
                name: item.name.to_string(),
                bytes: item.bytes,
                max: MAX_IMAGE_BYTES,
            })
        }
        AttachmentKind::File if item.bytes > MAX_FILE_BYTES => {
            Err(AttachmentLimitError::FileTooLarge {
                name: item.name.to_string(),
                bytes: item.bytes,
                max: MAX_FILE_BYTES,
            })
        }
        _ => Ok(()),
    }
}
