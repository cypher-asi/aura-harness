//! An integration's details as a form ([`CreateForm`]), shown in place on
//! its page: its facts, a row per setting, its key or its login, and
//! "Test connection" and "Disconnect".
//!
//! The stored key never reaches the UI ([`IntegrationView::stored`] only
//! says one exists), so the key row starts empty, its placeholder saying
//! whether one is stored. What is typed there shows as dots and goes only
//! into the [`IntegrationAction::Save`] sent.
//!
//! A setting's value is checked as the engine checks it
//! ([`crate::events::IntegrationFieldKind::reject`]), its error shown
//! under it; a login needs both halves. Save sends only what changed.

use crate::app::form_modal::{CreateForm, FieldText, FormAction};
use crate::events::{
    IntegrationAction, IntegrationChanges, IntegrationCredentials, IntegrationFieldValue,
    IntegrationFieldView, IntegrationState, IntegrationView, UiEvent,
};
use zui::kit::{Fact, FactTone, ModalField};

/// What the key row says while empty, with a key stored.
pub(crate) const KEY_STORED: &str = "stored · type a new one to replace it";

/// What an empty row says with nothing stored or set.
pub(crate) const NOT_SET: &str = "not set";

/// A row of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    /// Setting `n` of the view's `config`
    Setting(usize),
    /// A login's username
    Username,
    /// The key, or a login's password
    Secret,
    Test,
    Disconnect,
}

/// The form of one integration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IntegrationForm {
    /// The integration as last listed: its facts, and the values the
    /// settings started from
    view: IntegrationView,
    /// Each setting's value, in the view's order
    settings: Vec<FieldText>,
    username: FieldText,
    secret: FieldText,
    /// What the last Save said, or that one is on its way
    status: Option<String>,
}

impl IntegrationForm {
    /// `view`'s form with every value as stored.
    pub(crate) fn new(view: IntegrationView) -> Self {
        let settings = view
            .config
            .iter()
            .map(|field| FieldText::at_end(field.value.as_deref().unwrap_or_default()))
            .collect();
        Self {
            view,
            settings,
            username: FieldText::default(),
            secret: FieldText::default(),
            status: None,
        }
    }

    /// The integration's id.
    pub(crate) fn id(&self) -> &str {
        &self.view.id
    }

    /// The integration as last listed.
    pub(crate) const fn view(&self) -> &IntegrationView {
        &self.view
    }

    /// Take `view` for the facts, keeping what is typed.
    pub(crate) fn set_view(&mut self, view: IntegrationView) {
        self.view = view;
    }

    /// Say `status` on the form's status line.
    pub(crate) fn set_status(&mut self, status: Option<String>) {
        self.status = status;
    }

    /// The rows, top to bottom.
    fn rows(&self) -> Vec<Row> {
        let view = &self.view;
        let settings = (0..view.config.len()).map(Row::Setting);
        let username = view.takes_login.is_some().then_some(Row::Username);
        let signs_in = view.takes_login.is_some() || view.takes_key.is_some();
        settings
            .chain(username)
            .chain(signs_in.then_some(Row::Secret))
            .chain([Row::Test, Row::Disconnect])
            .collect()
    }

    fn row(&self, field: usize) -> Option<Row> {
        self.rows().get(field).copied()
    }

    fn index(&self, row: Row) -> usize {
        self.rows().iter().position(|r| *r == row).unwrap_or(0)
    }

    /// Setting `n`'s field as listed.
    fn setting(&self, n: usize) -> Option<&IntegrationFieldView> {
        self.view.config.get(n)
    }

    /// What is wrong with setting `n`'s value, if anything.
    fn setting_problem(&self, n: usize) -> Option<String> {
        let field = self.setting(n)?;
        field.kind.reject(&self.settings.get(n)?.text)
    }

    /// Whether setting `n` differs from its stored value.
    fn setting_changed(&self, n: usize) -> bool {
        let stored = self.setting(n).and_then(|f| f.value.as_deref());
        let typed = self.settings.get(n).map(|t| t.text.trim());
        typed.is_some_and(|typed| typed != stored.unwrap_or_default().trim())
    }

    /// What the key row says while empty.
    fn secret_placeholder(&self) -> &'static str {
        if self.view.stored {
            KEY_STORED
        } else {
            NOT_SET
        }
    }

    fn field(&self, row: Row) -> ModalField {
        let view = &self.view;
        let login = view.takes_login.as_ref();
        let typed_login = !self.username.text.trim().is_empty() || !self.secret.text.is_empty();
        match row {
            Row::Setting(n) => self.setting_field(n),
            Row::Username => {
                let label = login.map_or("Username", |l| l.username.as_str());
                let field = ModalField::text(label).placeholder(self.secret_placeholder());
                if typed_login {
                    field.required()
                } else {
                    field
                }
            }
            Row::Secret => {
                let label = login
                    .map(|l| l.password.as_str())
                    .or(view.takes_key.as_deref())
                    .unwrap_or("Key");
                let field = ModalField::secret(label).placeholder(self.secret_placeholder());
                if login.is_some() && typed_login {
                    field.required()
                } else {
                    field
                }
            }
            Row::Test => ModalField::action("Test connection"),
            Row::Disconnect => ModalField::action("Disconnect").disabled(!view.stored),
        }
    }

    /// Setting `n`'s row: a choice for a bool or a choice, else text.
    fn setting_field(&self, n: usize) -> ModalField {
        let Some(field) = self.setting(n) else {
            return ModalField::text("");
        };
        let value = self.settings.get(n).map_or("", |t| t.text.as_str());
        if field.kind.choices().is_empty() {
            ModalField::text(field.label.as_str())
                .placeholder(NOT_SET)
                .error(self.setting_problem(n))
        } else {
            ModalField::choice(field.label.as_str(), value)
        }
    }

    /// The settings that changed, as a Save sends them.
    fn changed_settings(&self) -> Vec<IntegrationFieldValue> {
        (0..self.settings.len())
            .filter(|&n| self.setting_changed(n))
            .filter_map(|n| {
                Some(IntegrationFieldValue {
                    key: self.setting(n)?.key.clone(),
                    value: self.settings.get(n)?.text.trim().to_string(),
                })
            })
            .collect()
    }

    /// The sign-in typed, or the row to fix first.
    fn credentials(&self) -> Result<Option<IntegrationCredentials>, usize> {
        let username = self.username.text.trim();
        let secret = &self.secret.text;
        if self.view.takes_login.is_none() {
            return Ok((!secret.is_empty()).then(|| IntegrationCredentials::Key {
                secret: secret.clone(),
            }));
        }
        match (username.is_empty(), secret.is_empty()) {
            (true, true) => Ok(None),
            (true, false) => Err(self.index(Row::Username)),
            (false, true) => Err(self.index(Row::Secret)),
            (false, false) => Ok(Some(IntegrationCredentials::Login {
                username: username.to_string(),
                password: secret.clone(),
            })),
        }
    }

    /// Facts about how it signs in: the key's, or the CLI's command.
    fn sign_in_facts(&self) -> Vec<Fact> {
        let view = &self.view;
        let mut facts = Vec::new();
        if let Some(login) = &view.login {
            facts.push(Fact::new("Sign in", login.as_str()));
        }
        if view.takes_key.is_some() || view.takes_login.is_some() {
            let (said, tone) = if view.stored {
                ("stored", FactTone::Success)
            } else {
                ("not stored", FactTone::Muted)
            };
            facts.push(Fact::new("Key", said).tone(tone));
        }
        facts
    }
}

/// How the state reads, and its tone.
const fn state_fact(state: IntegrationState) -> (&'static str, FactTone) {
    match state {
        IntegrationState::Connected => ("connected", FactTone::Success),
        IntegrationState::NotConnected => ("not connected", FactTone::Muted),
        IntegrationState::Failed => ("failed", FactTone::Error),
        IntegrationState::Busy => ("working…", FactTone::Plain),
        IntegrationState::Checking => ("checking…", FactTone::Muted),
    }
}

/// `label` saying `value`, when there is something to say.
fn fact_if(label: &str, value: &str) -> Option<Fact> {
    (!value.trim().is_empty()).then(|| Fact::new(label, value))
}

impl CreateForm for IntegrationForm {
    fn title(&self) -> String {
        self.view.name.to_uppercase()
    }

    fn confirm_label(&self) -> &'static str {
        "Save"
    }

    fn fields(&self) -> Vec<ModalField> {
        self.rows().into_iter().map(|row| self.field(row)).collect()
    }

    fn text(&self, field: usize) -> Option<&FieldText> {
        match self.row(field)? {
            Row::Setting(n) if self.setting(n)?.kind.choices().is_empty() => self.settings.get(n),
            Row::Username => Some(&self.username),
            Row::Secret => Some(&self.secret),
            Row::Setting(_) | Row::Test | Row::Disconnect => None,
        }
    }

    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        match self.row(field)? {
            Row::Setting(n) if self.setting(n)?.kind.choices().is_empty() => {
                self.settings.get_mut(n)
            }
            Row::Username => Some(&mut self.username),
            Row::Secret => Some(&mut self.secret),
            Row::Setting(_) | Row::Test | Row::Disconnect => None,
        }
    }

    fn cycle(&mut self, field: usize, forward: bool) {
        let Some(Row::Setting(n)) = self.row(field) else {
            return;
        };
        let Some(choices) = self.setting(n).map(|f| f.kind.choices()) else {
            return;
        };
        let Some(value) = self.settings.get_mut(n) else {
            return;
        };
        let count = choices.len();
        let next = match choices.iter().position(|c| *c == value.text) {
            Some(at) if forward => (at + 1) % count.max(1),
            Some(at) => (at + count - 1) % count.max(1),
            None => 0,
        };
        if let Some(choice) = choices.get(next) {
            *value = FieldText::at_end(choice);
        }
    }

    fn action(&self, field: usize) -> Option<FormAction> {
        match self.row(field)? {
            Row::Test => Some(FormAction::Test),
            Row::Disconnect => Some(FormAction::Disconnect),
            Row::Setting(_) | Row::Username | Row::Secret => None,
        }
    }

    fn edited(&mut self, _field: usize) {
        self.status = None;
    }

    fn changed(&self) -> bool {
        !self.changed_settings().is_empty()
            || !self.username.text.trim().is_empty()
            || !self.secret.text.is_empty()
    }

    fn facts(&self) -> Vec<Fact> {
        let view = &self.view;
        let (state, tone) = state_fact(view.state);
        let status = if view.status.trim().is_empty() {
            state.to_string()
        } else {
            format!("{state} · {}", view.status)
        };
        let mut facts = vec![Fact::new("Status", status).tone(tone)];
        facts.extend(fact_if("About", &view.description));
        facts.extend(fact_if("Provides", &view.provides.join(", ")));
        facts.extend(self.sign_in_facts());
        facts.extend(fact_if("Access", &view.access));
        facts.extend(fact_if("Tools", &view.tools.join(", ")));
        facts
    }

    fn status(&self) -> Option<String> {
        self.status.clone()
    }

    fn submit(&mut self) -> Result<UiEvent, usize> {
        let bad = (0..self.settings.len()).find(|&n| self.setting_problem(n).is_some());
        if let Some(n) = bad {
            return Err(self.index(Row::Setting(n)));
        }
        let changes = IntegrationChanges {
            config: self.changed_settings(),
            credentials: self.credentials()?,
        };
        if changes.is_empty() {
            return Err(0);
        }
        Ok(UiEvent::Integration {
            id: self.view.id.clone(),
            action: IntegrationAction::Save { changes },
        })
    }
}
