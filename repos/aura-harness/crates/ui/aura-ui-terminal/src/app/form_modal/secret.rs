//! NEW SECRET: a vault entry's kind, name, a login's username and its
//! value. The value shows as dots and goes only into the
//! [`VaultAction::Add`] sent. The username row is there for a login
//! only, so the rows after the name move with the kind.

use super::{CreateForm, FieldText};
use crate::events::{UiEvent, VaultAction, VaultKind};
use zui::kit::ModalField;

/// Longest entry name, in bytes (the vault's `EntryName::MAX_LEN`).
const MAX_NAME: usize = 128;

/// What the form says under a name the vault would refuse.
pub(crate) const SECRET_NAME_HINT: &str = "a-z, 0-9, . _ and -, up to 128";

/// A row of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Kind,
    Name,
    Username,
    Value,
}

/// The new-secret form's state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SecretForm {
    kind: VaultKind,
    name: FieldText,
    username: FieldText,
    value: FieldText,
}

/// Whether the vault takes `name` for an entry.
pub(crate) fn is_valid_entry_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

impl SecretForm {
    /// The rows, top to bottom, for the kind chosen.
    fn rows(&self) -> Vec<Row> {
        let login = self.kind == VaultKind::Login;
        [Row::Kind, Row::Name]
            .into_iter()
            .chain(login.then_some(Row::Username))
            .chain([Row::Value])
            .collect()
    }

    /// Row `field`'s text, for a text row.
    fn slot(&self, field: usize) -> Option<Row> {
        self.rows().get(field).copied()
    }

    /// The index of `row`, while it is shown.
    fn index(&self, row: Row) -> usize {
        self.rows().iter().position(|r| *r == row).unwrap_or(0)
    }

    /// What is wrong with the name typed; nothing while it is empty.
    fn name_problem(&self) -> Option<String> {
        let name = self.name.text.trim();
        (!name.is_empty() && !is_valid_entry_name(name)).then(|| SECRET_NAME_HINT.to_string())
    }
}

impl CreateForm for SecretForm {
    fn title(&self) -> String {
        "NEW SECRET".to_string()
    }

    fn fields(&self) -> Vec<ModalField> {
        self.rows()
            .into_iter()
            .map(|row| match row {
                Row::Kind => ModalField::choice("Kind", self.kind.label()),
                Row::Name => ModalField::text("Name")
                    .required()
                    .placeholder("otoy.main")
                    .error(self.name_problem()),
                Row::Username => ModalField::text("Username").required(),
                Row::Value => ModalField::secret("Value").required(),
            })
            .collect()
    }

    fn text(&self, field: usize) -> Option<&FieldText> {
        match self.slot(field)? {
            Row::Kind => None,
            Row::Name => Some(&self.name),
            Row::Username => Some(&self.username),
            Row::Value => Some(&self.value),
        }
    }

    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        match self.slot(field)? {
            Row::Kind => None,
            Row::Name => Some(&mut self.name),
            Row::Username => Some(&mut self.username),
            Row::Value => Some(&mut self.value),
        }
    }

    fn lowercase(&self, field: usize) -> bool {
        self.slot(field) == Some(Row::Name)
    }

    fn cycle(&mut self, field: usize, forward: bool) {
        if self.slot(field) != Some(Row::Kind) {
            return;
        }
        let kinds = VaultKind::ALL;
        let at = kinds
            .iter()
            .position(|kind| *kind == self.kind)
            .unwrap_or(0);
        let next = if forward {
            (at + 1) % kinds.len()
        } else {
            (at + kinds.len() - 1) % kinds.len()
        };
        self.kind = kinds.get(next).copied().unwrap_or_default();
    }

    fn submit(&mut self) -> Result<UiEvent, usize> {
        let name = self.name.text.trim().to_string();
        if name.is_empty() || self.name_problem().is_some() {
            return Err(self.index(Row::Name));
        }
        let username =
            (self.kind == VaultKind::Login).then(|| self.username.text.trim().to_string());
        if username.as_ref().is_some_and(String::is_empty) {
            return Err(self.index(Row::Username));
        }
        if self.value.text.is_empty() {
            return Err(self.index(Row::Value));
        }
        Ok(UiEvent::Vault(VaultAction::Add {
            name,
            kind: self.kind,
            username,
            secret: self.value.text.clone(),
        }))
    }
}
