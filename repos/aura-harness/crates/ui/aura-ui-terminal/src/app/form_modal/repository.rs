//! Edit the canonical repository, not the channel project or its folder.
use super::{CreateForm, FieldText};
use crate::events::{ChannelProjectView, UiEvent};
use zui_kit::ModalField;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepositoryForm {
    channel_id: String,
    candidate: FieldText,
}

impl RepositoryForm {
    pub(crate) fn new(channel_id: &str, slug: &str) -> Self {
        Self {
            channel_id: channel_id.into(),
            candidate: FieldText::at_end(slug),
        }
    }

    fn valid(&self) -> bool {
        ChannelProjectView::valid_github_slug(self.candidate.text.trim())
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
        vec![ModalField::text("GitHub owner/name")
            .required()
            .error((!self.valid()).then(|| "Expected owner/name".into()))]
    }
    fn text(&self, field: usize) -> Option<&FieldText> {
        (field == 0).then_some(&self.candidate)
    }
    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        (field == 0).then_some(&mut self.candidate)
    }
    fn submit(&mut self) -> Result<UiEvent, usize> {
        if !self.valid() {
            return Err(0);
        }
        Ok(UiEvent::RefreshProjectRepository {
            channel_id: self.channel_id.clone(),
            candidate: self.candidate.text.trim().into(),
        })
    }
}
