//! `/cloud machines` and `/cloud destroy-machine <name>`: the signed-in
//! account's cloud machines, which need no agent on screen. The app lists
//! them and destroys a named one only when no agent is recorded on it.

use super::super::{App, NotificationType};
use crate::events::UiEvent;
use crate::host::CloudMachinesRequest;

/// How `/cloud destroy-machine` is used, shown when it isn't.
const DESTROY_USAGE: &str = "Use `/cloud destroy-machine <name>` with one machine name; \
                             `/cloud machines` lists the names.";

/// What a `/cloud` argument asks of the account's machines: `None` when
/// it is about something else, `Some(Err)` for a destroy without exactly
/// one name.
fn parse(arg: &str) -> Option<Result<CloudMachinesRequest, &'static str>> {
    if arg == "machines" {
        return Some(Ok(CloudMachinesRequest::List));
    }
    let rest = arg.strip_prefix("destroy-machine")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let mut names = rest.split_whitespace();
    Some(match (names.next(), names.next()) {
        (Some(name), None) => Ok(CloudMachinesRequest::Destroy { name: name.into() }),
        _ => Err(DESTROY_USAGE),
    })
}

impl App {
    /// Run `/cloud <arg>` when it is about the account's machines; whether
    /// it was.
    pub(super) fn account_machines_command(&mut self, arg: &str) -> bool {
        let Some(request) = parse(arg) else {
            return false;
        };
        match request {
            Ok(request) => {
                let asked = asked_note(&request);
                if self.try_send_event(UiEvent::CloudMachines(request)) {
                    self.notify(&asked, NotificationType::Success);
                } else {
                    self.notify(NOT_SENT, NotificationType::Warning);
                }
            }
            Err(usage) => self.notify(usage, NotificationType::Warning),
        }
        true
    }
}

/// Shown when the request can't reach the session.
const NOT_SENT: &str = "The session is not connected; nothing was asked";

/// What the toast says once `request` went out: aura-api can take up to
/// two minutes, and the answer arrives in the chat.
fn asked_note(request: &CloudMachinesRequest) -> String {
    let asked = match request {
        CloudMachinesRequest::List => "Asking aura-api for your cloud machines".to_string(),
        CloudMachinesRequest::Destroy { name } => {
            format!("Asking aura-api to destroy cloud machine {name}")
        }
    };
    format!("{asked}; it can take up to 2 minutes, and the answer comes in this chat")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machines_and_destroy_machine_parse_and_other_arguments_pass_through() {
        let destroy = |name: &str| Some(Ok(CloudMachinesRequest::Destroy { name: name.into() }));
        let cases = [
            ("machines", Some(Ok(CloudMachinesRequest::List))),
            ("destroy-machine aura-vm-a", destroy("aura-vm-a")),
            ("destroy-machine \t aura-vm-a ", destroy("aura-vm-a")),
            ("destroy-machine", Some(Err(DESTROY_USAGE))),
            ("destroy-machine a b", Some(Err(DESTROY_USAGE))),
            ("destroy-machines", None),
            ("destroy", None),
            ("", None),
        ];
        for (arg, want) in cases {
            assert_eq!(parse(arg), want, "{arg:?}");
        }
    }

    #[test]
    fn the_asked_note_names_the_request_and_where_the_answer_comes() {
        let destroy = CloudMachinesRequest::Destroy {
            name: "aura-vm-x".into(),
        };
        assert_eq!(
            asked_note(&destroy),
            "Asking aura-api to destroy cloud machine aura-vm-x; it can take up to 2 minutes, \
             and the answer comes in this chat"
        );
        assert!(asked_note(&CloudMachinesRequest::List)
            .starts_with("Asking aura-api for your cloud machines; "));
    }

    #[test]
    fn a_request_that_cannot_be_sent_says_nothing_was_asked() {
        let mut app = App::new();
        app.link.event_tx = None;
        assert!(app.account_machines_command("destroy-machine aura-vm-x"));
        assert_eq!(
            app.notifications.current(),
            Some(&(NOT_SENT.to_string(), NotificationType::Warning))
        );
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        drop(rx);
        app.link.event_tx = Some(tx);
        assert!(app.account_machines_command("machines"));
        assert_eq!(
            app.notifications.current().map(|(_, kind)| *kind),
            Some(NotificationType::Warning)
        );
    }
}
