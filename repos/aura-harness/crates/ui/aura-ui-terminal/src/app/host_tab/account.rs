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
                if let Some(tx) = &self.link.event_tx {
                    let _ = tx.try_send(UiEvent::CloudMachines(request));
                }
            }
            Err(usage) => self.notify(usage, NotificationType::Warning),
        }
        true
    }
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
}
