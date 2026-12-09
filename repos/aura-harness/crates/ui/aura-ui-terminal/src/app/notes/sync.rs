//! A root's sync with textcat's cloud in the list: its state beside the
//! root's name, and `s` on the root to turn it on (asking for the
//! library's name, the folder's by default) or off. While signed out,
//! `s` goes Home and asks for the zOS email and password instead, since
//! Notes takes every key while it is in front.

use super::rows::NotesRow;
use super::{App, Field, FieldPurpose, NotesFocus, NotesState};
use aura_core_notes::RootId;
use aura_ui::events::{NotesRequest, SyncStatus};

impl App {
    /// `s` on the row picked.
    pub(super) fn notes_sync_key(&mut self, picked: Option<&NotesRow>) {
        let Some(NotesRow::Root { id, name, .. }) = picked else {
            return;
        };
        let state = self.shell.notes.sync.get(id).map(|sync| &sync.state);
        match state {
            Some(SyncStatus::SignedOut) => {
                self.switch_shell_app(crate::app::shell::ShellApp::Home);
                self.start_login();
            }
            None | Some(SyncStatus::Off | SyncStatus::LibraryGone) => {
                let purpose = FieldPurpose::SyncLibrary(id.clone());
                let text = name.clone();
                self.shell.notes.focus = NotesFocus::Field(Field { purpose, text });
            }
            Some(_) => self.notes_request(NotesRequest::StopSync(id.clone())),
        }
    }
}

impl NotesState {
    /// What the list shows beside `root`'s name about its sync; nothing
    /// while it is off.
    pub(crate) fn sync_label(&self, root: &RootId) -> Option<String> {
        let sync = self.sync.get(root)?;
        let library = sync.library.as_deref().unwrap_or("the cloud");
        let label = match &sync.state {
            SyncStatus::Off => return None,
            SyncStatus::Linking => format!("linking {library}…"),
            SyncStatus::Syncing => format!("syncing {library}"),
            SyncStatus::Synced { .. } => format!("synced · {library}"),
            SyncStatus::Offline => "offline · tries again".to_owned(),
            SyncStatus::SignedOut => "sign in to sync · s".to_owned(),
            SyncStatus::LibraryGone => "its cloud library was deleted".to_owned(),
            SyncStatus::MissingFolder => "folder missing · sync waits".to_owned(),
            SyncStatus::Failed { message } => format!("sync: {message}"),
        };
        Some(label)
    }
}

#[cfg(test)]
mod tests {
    use crate::app::shell::ShellApp;
    use crate::app::tests_support::app_with_agents;
    use crate::app::App;
    use aura_core_notes::RootId;
    use aura_ui::events::{NotesRequest, NotesUpdate, RootSync, RootView, SyncStatus};
    use aura_ui::{UiCommand, UiEvent};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use tokio::sync::mpsc::Receiver;

    fn root() -> RootId {
        RootId::new("notes").unwrap()
    }

    fn requests(rx: &mut Receiver<UiEvent>) -> Vec<NotesRequest> {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| match event {
                UiEvent::Notes(request) => Some(request),
                _ => None,
            })
            .collect()
    }

    fn press(app: &mut App, code: KeyCode) {
        app.notes_key(KeyEvent::new(code, KeyModifiers::empty()));
    }

    /// Notes in front with one root, picked.
    fn with_root() -> (App, Receiver<UiEvent>) {
        let (mut app, mut rx) = app_with_agents();
        app.switch_shell_app(ShellApp::Notes);
        let view = RootView {
            id: root(),
            name: "My notes".into(),
            dir: "/n".into(),
        };
        app.process_command(UiCommand::Notes(NotesUpdate::SetRoots(vec![view])));
        let rows = app.shell.notes.rows();
        let at = rows
            .iter()
            .position(|row| matches!(row, super::NotesRow::Root { .. }));
        app.shell.notes.row = at.unwrap();
        requests(&mut rx);
        (app, rx)
    }

    fn state(app: &mut App, state: SyncStatus) {
        let sync = RootSync {
            root: root(),
            library: Some("My notes".into()),
            state,
        };
        app.process_command(UiCommand::Notes(NotesUpdate::Sync(sync)));
    }

    #[test]
    fn s_on_a_root_asks_for_its_library_and_turns_sync_on() {
        let (mut app, mut rx) = with_root();
        assert_eq!(app.shell.notes.sync_label(&root()), None, "off by default");
        press(&mut app, KeyCode::Char('s'));
        press(&mut app, KeyCode::Char('!'));
        press(&mut app, KeyCode::Enter);
        let asked = requests(&mut rx);
        assert_eq!(
            asked,
            [NotesRequest::SetSync {
                root: root(),
                library: Some("My notes!".into()),
            }]
        );
        state(&mut app, SyncStatus::Synced { at_ms: 1 });
        let label = app.shell.notes.sync_label(&root());
        assert_eq!(label.as_deref(), Some("synced · My notes"));
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(requests(&mut rx), [NotesRequest::StopSync(root())]);
    }

    #[test]
    fn signed_out_s_goes_home_to_sign_in() {
        let (mut app, _rx) = with_root();
        state(&mut app, SyncStatus::SignedOut);
        let label = app.shell.notes.sync_label(&root());
        assert_eq!(label.as_deref(), Some("sign in to sync · s"));
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(app.shell.app, ShellApp::Home);
        assert_eq!(app.chat_state, crate::app::AppState::LoginEmail);
    }
}
