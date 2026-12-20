//! The limits of one message's attachments: how many, and how large an
//! image the model takes. There is no limit on the size of a file or of
//! a message's attachments together: see "No size limit on files" in the
//! parent module's docs before adding one.

use super::{format_size, AttachmentKind, MAX_ATTACHMENTS, MAX_IMAGES, MAX_IMAGE_BYTES};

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
    /// An image over [`MAX_IMAGE_BYTES`] offered to the model as an image.
    /// Senders avoid it by attaching such an image as a file
    /// ([`image_kind`]).
    #[error("{name} is {}; the model takes an image of at most {}", format_size(*bytes), format_size(*max))]
    ImageTooLarge {
        /// The image
        name: String,
        /// Its size
        bytes: u64,
        /// The limit
        max: u64,
    },
}

/// What an image of `bytes` bytes is attached as: an image the model
/// sees when the model takes that much, else a file the agent reads from
/// its workspace. No image is refused for its size.
#[must_use]
pub const fn image_kind(bytes: u64) -> AttachmentKind {
    if bytes > MAX_IMAGE_BYTES {
        AttachmentKind::File
    } else {
        AttachmentKind::Image
    }
}

/// Check one message's attachments against every limit, in order: how
/// many, how many images, and each image's size. A file's size is never
/// checked, nor is the total.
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
    for item in items {
        if item.kind == AttachmentKind::Image && item.bytes > MAX_IMAGE_BYTES {
            return Err(AttachmentLimitError::ImageTooLarge {
                name: item.name.to_string(),
                bytes: item.bytes,
                max: MAX_IMAGE_BYTES,
            });
        }
    }
    Ok(())
}
