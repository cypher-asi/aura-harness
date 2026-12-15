//! What a tap, a keystroke or a scroll does.

use super::{App, Backend, Screen};
use crate::keys::{self, Field, Target};
use crate::worker::Work;
use aura_ui_relay::{Author, Command, Message};
use std::time::Instant;
use uuid::Uuid;
use zeroize::Zeroizing;
use zui::event::KeyCode;
use zui::kit::{TextInput, TextInputProps, TextInputState};
use zui::{Component, Cx, Event, Point};

impl App {
    /// A tap at `at`, in points from the frame's top left.
    pub fn tap(&mut self, at: Point) {
        let key = self.frame.hit(at).map(|key| key.as_str().to_string());
        let activated = key.is_some_and(|key| self.activate(&key));
        if !activated {
            self.focus_on(None);
        }
    }

    /// Do what the control keyed `key` does, as a tap on it would;
    /// whether `key` names one. Hosts call it for their own controls over
    /// the frame ([`App::controls`]).
    pub fn activate(&mut self, key: &str) -> bool {
        let Some(target) = keys::target(key) else {
            return false;
        };
        self.mark_changed();
        if !matches!(target, Target::Field(_) | Target::Send) {
            self.focus_on(None);
        }
        match target {
            Target::Back => self.back(),
            Target::SignIn => self.sign_in(),
            Target::SignOut => self.sign_out(),
            Target::Send => self.send_message(),
            Target::Stop => self.stop(),
            Target::Field(field) => self.focus_on(Some(field)),
            Target::Desktop(id) => self.screen = Screen::Channels(id),
            Target::Channel(id) => self.open_channel(id),
            Target::Allow(id) => self.answer(Command::Approve { request: id }),
            Target::Deny(id) => self.answer(Command::Deny { request: id }),
        }
        true
    }

    /// Text typed into the focused field.
    pub fn type_text(&mut self, text: &str) {
        self.edit(&Event::Text(text.to_string()));
    }

    /// A key pressed: Enter moves on or sends, the rest edits the field.
    pub fn press(&mut self, key: KeyCode) {
        match (self.focus, key) {
            (Some(Field::Email), KeyCode::Enter) => self.focus_on(Some(Field::Password)),
            (Some(Field::Password), KeyCode::Enter) => self.sign_in(),
            (Some(Field::Composer), KeyCode::Enter) => self.send_message(),
            (_, KeyCode::Escape) => self.focus_on(None),
            _ => self.edit(&Event::key(key)),
        }
        self.mark_changed();
    }

    /// The host's own text field `field` now holds `text`.
    pub fn set_field(&mut self, field: Field, text: &str) {
        let input = self.input_mut(field);
        *input = TextInputState::with_text(text);
        self.mark_changed();
    }

    /// The timeline dragged or wheeled by `dy` points; positive shows
    /// older entries.
    pub fn scroll(&mut self, dy: f32) {
        self.scroll = (self.scroll + dy).max(0.0);
        self.mark_changed();
    }

    /// Move the keyboard's focus to `field`, or off every field.
    pub fn focus_on(&mut self, field: Option<Field>) {
        if self.focus == field {
            return;
        }
        if let Some(old) = self.focus.take() {
            self.edit_field(old, &Event::Focus(false));
        }
        if let Some(new) = field {
            self.focus = Some(new);
            self.edit_field(new, &Event::Focus(true));
        }
        self.mark_changed();
    }

    fn edit(&mut self, event: &Event) {
        if let Some(field) = self.focus {
            self.edit_field(field, event);
        }
    }

    fn edit_field(&mut self, field: Field, event: &Event) {
        let props = TextInputProps::new(field.key(), "");
        let theme = crate::view::theme();
        let bounds = self.frame.bounds(&props.key);
        let cx = Cx::new(Instant::now(), bounds, theme);
        let input = self.input_mut(field);
        let _ = TextInput::update(&props, input, event, &cx);
        self.mark_changed();
    }

    fn back(&mut self) {
        self.screen = match &self.screen {
            Screen::Channel(desktop, _) => Screen::Channels(*desktop),
            // Drawn in its desktop, the app has only this one.
            Screen::Channels(desktop) if self.is_local() => Screen::Channels(*desktop),
            Screen::Channels(_) | Screen::Desktops => Screen::Desktops,
            Screen::SignIn => Screen::SignIn,
        };
        self.scroll = 0.0;
    }

    fn open_channel(&mut self, id: String) {
        if let Screen::Channels(desktop) = self.screen {
            self.screen = Screen::Channel(desktop, id);
            self.scroll = 0.0;
        }
    }

    fn sign_in(&mut self) {
        let email = self.email.text.trim().to_string();
        let password = Zeroizing::new(self.password.text.clone());
        if email.is_empty() || password.is_empty() || self.signing_in {
            self.notice = Some("Enter your email and password.".to_string());
            return;
        }
        if matches!(self.backend, Backend::Offline) {
            self.notice = Some(super::NO_API.to_string());
        }
        if let Backend::Network(worker) = &self.backend {
            self.signing_in = true;
            self.notice = None;
            worker.send(Work::SignIn { email, password });
        }
    }

    fn sign_out(&mut self) {
        if let Backend::Network(worker) = &self.backend {
            worker.send(Work::SignOut);
        }
    }

    fn send_message(&mut self) {
        let Screen::Channel(desktop, channel) = self.screen.clone() else {
            return;
        };
        let text = self.composer.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.composer = TextInputState::default();
        if self.focus == Some(Field::Composer) {
            self.edit_field(Field::Composer, &Event::Focus(true));
        }
        self.scroll = 0.0;
        self.echo(desktop, &channel, &text);
        self.command(desktop, Command::Send { channel, text });
    }

    /// Show `text` as sent at once; the desktop's next state replaces it.
    fn echo(&mut self, desktop: Uuid, channel: &str, text: &str) {
        if matches!(self.backend, Backend::Demo) {
            return;
        }
        let device = self.desktops.iter_mut().find(|d| d.device_id == desktop);
        let found = device.and_then(|d| d.state.channels.iter_mut().find(|c| c.id == channel));
        if let Some(channel) = found {
            channel.messages.push(Message {
                author: Author::User,
                text: text.to_string(),
                at_ms: None,
            });
        }
    }

    fn stop(&mut self) {
        if let Screen::Channel(desktop, channel) = self.screen.clone() {
            self.command(desktop, Command::Stop { channel });
        }
    }

    /// Answer an approval of the open channel, and drop it at once.
    fn answer(&mut self, command: Command) {
        let Screen::Channel(desktop, _) = self.screen.clone() else {
            return;
        };
        if let Command::Approve { request } | Command::Deny { request } = &command {
            for device in &mut self.desktops {
                for channel in &mut device.state.channels {
                    channel.approvals.retain(|a| a.id != *request);
                }
            }
        }
        self.command(desktop, command);
    }

    fn command(&mut self, desktop: Uuid, command: Command) {
        match &mut self.backend {
            Backend::Network(worker) => worker.send(Work::Send {
                device: desktop,
                command,
            }),
            Backend::Demo => crate::demo::apply(&mut self.desktops, &command),
            Backend::Local(waiting) => waiting.push(command),
            Backend::Offline => {}
        }
    }
}
