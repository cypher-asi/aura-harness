//! Info → Project's EDIT REPOSITORY dialog: the repository's name after a
//! rename on GitHub. It edits the canonical repository, never the channel,
//! the project or its folder.
use super::{CreateForm, FieldText};
use crate::events::{ChannelProjectEvent, ChannelProjectView, UiEvent};
use zui::kit::ModalField;

/// The dialog's fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepositoryForm {
    channel_id: String,
    candidate: FieldText,
    /// GitHub's numeric id, for a repository whose id was never verified
    repository_id: FieldText,
}

impl RepositoryForm {
    pub(crate) fn new(channel_id: &str, slug: &str) -> Self {
        Self {
            channel_id: channel_id.into(),
            candidate: FieldText::at_end(slug),
            repository_id: FieldText::at_end(""),
        }
    }

    fn valid(&self) -> bool {
        ChannelProjectView::valid_github_slug(self.candidate.text.trim())
    }

    /// The id typed, `Ok(None)` when left empty.
    fn id(&self) -> Result<Option<u64>, ()> {
        match self.repository_id.text.trim() {
            "" => Ok(None),
            text => text
                .parse::<u64>()
                .ok()
                .filter(|id| *id != 0)
                .map(Some)
                .ok_or(()),
        }
    }
}

impl CreateForm for RepositoryForm {
    fn title(&self) -> String {
        "EDIT REPOSITORY".into()
    }
    fn confirm_label(&self) -> &'static str {
        "Save"
    }
    fn fields(&self) -> Vec<ModalField> {
        vec![
            ModalField::text("GitHub owner/name")
                .required()
                .error((!self.valid()).then(|| "Expected owner/name".into())),
            ModalField::text("Repository ID (optional, checked with GitHub)")
                .error(self.id().is_err().then(|| "Expected a number".into())),
        ]
    }
    fn text(&self, field: usize) -> Option<&FieldText> {
        match field {
            0 => Some(&self.candidate),
            1 => Some(&self.repository_id),
            _ => None,
        }
    }
    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        match field {
            0 => Some(&mut self.candidate),
            1 => Some(&mut self.repository_id),
            _ => None,
        }
    }
    fn submit(&mut self) -> Result<UiEvent, usize> {
        if !self.valid() {
            return Err(0);
        }
        let repository_id = self.id().map_err(|()| 1usize)?;
        Ok(UiEvent::ChannelProject(
            ChannelProjectEvent::RefreshRepository {
                channel_id: self.channel_id.clone(),
                candidate: self.candidate.text.trim().into(),
                repository_id,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(slug: &str, id: &str) -> RepositoryForm {
        let mut form = RepositoryForm::new("c1", slug);
        form.repository_id = FieldText::at_end(id);
        form
    }

    /// The event's name and id, or the field the dialog stays on.
    fn sent(slug: &str, id: &str) -> Result<(String, String, Option<u64>), usize> {
        match typed(slug, id).submit()? {
            UiEvent::ChannelProject(ChannelProjectEvent::RefreshRepository {
                channel_id,
                candidate,
                repository_id,
            }) => Ok((channel_id, candidate, repository_id)),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn the_dialog_sends_the_name_and_an_id_only_when_typed() {
        let zpay = || ("c1".to_string(), "cypher-asi/zpay".to_string());
        let (channel, slug) = zpay();
        assert_eq!(sent(" cypher-asi/zpay ", ""), Ok((channel, slug, None)));
        let (channel, slug) = zpay();
        assert_eq!(
            sent("cypher-asi/zpay", "1147726526"),
            Ok((channel, slug, Some(1_147_726_526)))
        );
    }

    #[test]
    fn a_bad_name_or_id_keeps_the_dialog_on_its_field() {
        assert_eq!(sent("zpay", ""), Err(0));
        assert_eq!(sent("cypher-asi/zpay", "12x"), Err(1));
        assert_eq!(sent("cypher-asi/zpay", "0"), Err(1));
    }
}
