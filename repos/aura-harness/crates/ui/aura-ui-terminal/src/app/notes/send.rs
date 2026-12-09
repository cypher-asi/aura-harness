//! "Send to channel…": the note open goes to a channel's chat, as a
//! message to its coordinator carrying the note (`<file>` block, cut at
//! 64 KiB as an attachment is). `c` in the list, or Ctrl+Shift+S
//! anywhere in Notes, asks which channel in the search row: typing
//! narrows the channels by slug or title, Tab steps to the next one,
//! Enter sends to the one shown and Esc drops it.

use super::{App, Field, FieldPurpose, NotesFocus};
use crate::app::NotificationType;
use aura_core_notes::attach::attach_block;
use aura_core_notes::NoteRef;
use aura_ui::events::UiEvent;

/// A channel the note can go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelChoice {
    pub(crate) slug: String,
    pub(crate) title: String,
    /// Its coordinator, whose chat is the channel's
    pub(crate) coordinator: String,
}

/// The choices `typed` narrows `choices` to: those whose slug or title
/// starts with it first, then those holding it, ignoring case.
#[must_use]
pub(crate) fn matching<'a>(choices: &'a [ChannelChoice], typed: &str) -> Vec<&'a ChannelChoice> {
    let typed = typed.trim().trim_start_matches('#').to_lowercase();
    let starts = |c: &ChannelChoice| {
        c.slug.to_lowercase().starts_with(&typed) || c.title.to_lowercase().starts_with(&typed)
    };
    let holds = |c: &ChannelChoice| {
        c.slug.to_lowercase().contains(&typed) || c.title.to_lowercase().contains(&typed)
    };
    let mut found: Vec<&ChannelChoice> = choices.iter().filter(|c| starts(c)).collect();
    found.extend(choices.iter().filter(|c| !starts(c) && holds(c)));
    found
}

/// What the search row shows while the field asks for a channel: the
/// channel Enter sends to, then what was typed when it isn't that
/// channel's name, so it fits the panel.
#[must_use]
pub(crate) fn send_field_text(choices: &[ChannelChoice], typed: &str) -> String {
    let shown = matching(choices, typed).first().map(|c| c.slug.as_str());
    match shown {
        Some(slug) if typed.trim().trim_start_matches('#') == slug || typed.is_empty() => {
            format!("\u{2192} #{slug}\u{258f}")
        }
        Some(slug) => format!("\u{2192} #{slug} {typed}\u{258f}"),
        None => format!("\u{2192} no channel {typed}\u{258f}"),
    }
}

/// Tab in the field: the next channel after the one shown.
pub(crate) fn next_choice(field: &mut Field) {
    let FieldPurpose::SendTo { choices, .. } = &field.purpose else {
        return;
    };
    let shown = matching(choices, &field.text)
        .first()
        .map(|c| c.slug.clone());
    let at = shown
        .and_then(|slug| choices.iter().position(|c| c.slug == slug))
        .map_or(0, |at| (at + 1) % choices.len());
    if let Some(next) = choices.get(at) {
        field.text.clone_from(&next.slug);
    }
}

impl App {
    /// Ask which channel the note open goes to.
    pub(crate) fn ask_send_to_channel(&mut self) {
        let Some(note) = self.shell.notes.note.as_ref().map(|o| o.view.note.clone()) else {
            self.shell.notes.failure = Some("Open a note to send it to a channel.".to_owned());
            return;
        };
        let choices: Vec<ChannelChoice> = (self.channels().iter())
            .filter(|channel| !channel.archived && !channel.coordinator_id.is_empty())
            .map(|channel| ChannelChoice {
                slug: channel.slug.clone(),
                title: channel.title.clone(),
                coordinator: channel.coordinator_id.clone(),
            })
            .collect();
        if choices.is_empty() {
            self.shell.notes.failure = Some("There is no channel to send to.".to_owned());
            return;
        }
        self.shell.notes.focus = NotesFocus::Field(Field {
            purpose: FieldPurpose::SendTo { note, choices },
            text: String::new(),
        });
    }

    /// Enter in the field: send `note` to the channel shown.
    pub(crate) fn send_note_to_channel(
        &mut self,
        note: &NoteRef,
        choices: &[ChannelChoice],
        typed: &str,
    ) {
        let Some(channel) = matching(choices, typed).first().copied().cloned() else {
            self.shell.notes.failure = Some(format!("No channel matches {typed:?}."));
            return;
        };
        let Some(open) = self
            .shell
            .notes
            .note
            .as_ref()
            .filter(|o| &o.view.note == note)
        else {
            return;
        };
        let name = note.path.file_name();
        let block = attach_block(name, open.editor.text());
        let text = format!("Shared from Notes: {}\n\n{block}", note.path.stem());
        self.try_send_event(UiEvent::UserMessage {
            agent_id: channel.coordinator,
            text,
            shown: false,
            attachments: Vec::new(),
        });
        self.notifications.show(Some((
            format!("Sent {} to #{}", note.path.stem(), channel.slug),
            NotificationType::Success,
        )));
    }
}
