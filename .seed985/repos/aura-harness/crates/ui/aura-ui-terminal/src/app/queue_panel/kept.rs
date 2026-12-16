//! The attachments a queued message already carries, while it is edited.
//!
//! The event loop holds a queued message's attachments, staged in its
//! upload store; the input never gets their bytes back. While the
//! message is edited, each `[image N]` or `[file N]` chip of its text is
//! a kept attachment: a live token in the input, shown in the ATTACHED
//! strip with the thumbnail and caption the chat kept for the message
//! ([`QueuedAttachments`]) when it has them. Deleting the chip drops the
//! attachment from the message when the edit is saved, as the event
//! loop keeps only the attachments the new text still names. Attachments
//! added in the edit are numbered after the kept ones and go with it.

use crate::app::image_preview::ImagePreview;
use crate::app::images::{caption_of, QueuedAttachments};
use crate::app::App;
use crate::events::AttachmentKind;
use std::sync::Arc;

/// An attachment the queued message being edited already carries.
#[derive(Debug, Clone)]
pub(crate) struct KeptAttachment {
    pub(crate) kind: AttachmentKind,
    pub(crate) label: usize,
    /// How the ATTACHED strip names it
    pub(crate) caption: String,
    /// An image's thumbnail, when the chat kept its bytes
    pub(crate) preview: Option<Arc<ImagePreview>>,
}

impl KeptAttachment {
    /// Its chip in the message's text.
    pub(crate) fn chip(&self) -> String {
        self.kind.chip(self.label)
    }
}

/// The attachments of a queued message reading `text`: one per chip in
/// it, with what `queued` keeps of it to show.
pub(super) fn kept_of(text: &str, queued: Option<&QueuedAttachments>) -> Vec<KeptAttachment> {
    let views = queued.map_or(&[][..], |queued| &queued.views[..]);
    chips_in(text)
        .into_iter()
        .map(|(kind, label)| {
            let view = views.iter().find(|v| (v.kind, v.label) == (kind, label));
            let preview = view
                .filter(|view| view.kind == AttachmentKind::Image)
                .and_then(|view| {
                    let bytes = view.preview.as_ref()?;
                    Some(ImagePreview::new(bytes.to_vec(), &view.media_type))
                });
            KeptAttachment {
                kind,
                label,
                caption: view.map_or_else(|| kind.chip(label), caption_of),
                preview,
            }
        })
        .collect()
}

/// Every distinct `[image N]` and `[file N]` chip of `text`, in order.
fn chips_in(text: &str) -> Vec<(AttachmentKind, usize)> {
    let mut chips: Vec<(AttachmentKind, usize)> = Vec::new();
    for (at, _) in text.match_indices('[') {
        let rest = &text[at + 1..];
        let found = [
            ("image ", AttachmentKind::Image),
            ("file ", AttachmentKind::File),
        ]
        .into_iter()
        .find_map(|(word, kind)| {
            let digits = rest.strip_prefix(word)?;
            let (number, _) = digits.split_once(']')?;
            let label = number.parse::<usize>().ok().filter(|label| *label > 0)?;
            Some((kind, label))
        });
        if let Some(chip) = found.filter(|chip| !chips.contains(chip)) {
            chips.push(chip);
        }
    }
    chips
}

impl App {
    /// The attachments the queued message being edited carries whose
    /// chip is still in the input; none outside an edit.
    #[must_use]
    pub(crate) fn kept_attachments(&self) -> &[KeptAttachment] {
        self.queue_panel
            .editing
            .as_ref()
            .map_or(&[], |edit| &edit.kept[..])
    }

    /// Forget the kept attachments whose chip left the input.
    pub(in crate::app) fn prune_kept(&mut self) {
        let text = &self.input.text;
        if let Some(edit) = self.queue_panel.editing.as_mut() {
            edit.kept.retain(|kept| text.contains(&kept.chip()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AttachmentKind::{File, Image};

    #[test]
    fn the_chips_of_a_text_are_found_once_each_in_order() {
        let text = "see [image 2] and [file 1], again [image 2]; not [image x] [image 0]";
        assert_eq!(chips_in(text), [(Image, 2), (File, 1)]);
        assert!(chips_in("[image] [file 3").is_empty());
    }

    #[test]
    fn a_chip_with_nothing_kept_reads_as_its_chip() {
        let kept = kept_of("a [file 4]", None);
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].kind, kept[0].label), (File, 4));
        assert_eq!(kept[0].caption, "[file 4]");
        assert!(kept[0].preview.is_none());
    }
}
