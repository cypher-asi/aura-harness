//! `/cloud machines` and `/cloud destroy-machine <name>`: the signed-in
//! account's cloud machines, listed in the active chat, and one with no
//! agent on it destroyed at the user's request, freeing its slot. The
//! hub decides what may be destroyed
//! (`aura_engine_cloud::hub::machines::account`); this only asks and
//! says how it went.

use super::*;
use aura_engine_cloud::hub::machines::account::AccountMachine;
use aura_engine_cloud::MachineStatus;
use aura_ui::host::CloudMachinesRequest;

/// List the account's machines, or destroy the one named, as `request`
/// asks; the answer shows in the active chat.
pub(in crate::event_loop) async fn handle_account_machines(
    state: &mut LoopState<'_>,
    request: CloudMachinesRequest,
) {
    let agent = state.active;
    let hub = match connect(state, agent, None).await {
        Ok(hub) => hub,
        Err(why) => {
            system(
                state,
                agent,
                format!("Cloud machines are unavailable: {why}"),
            )
            .await;
            return;
        }
    };
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let note = answer(&hub, request).await;
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}

/// What `request` came to, as said in the chat.
async fn answer(hub: &CloudHub, request: CloudMachinesRequest) -> String {
    match request {
        CloudMachinesRequest::List => match hub.account_machines().await {
            Ok(machines) => machines_note(&machines),
            Err(err) => format!("Could not list your cloud machines: {err}"),
        },
        CloudMachinesRequest::Destroy { name } => {
            match hub.destroy_agentless_machine(&name).await {
                Ok(()) => format!("Destroyed cloud machine {name}; its slot is free."),
                Err(err) => format!("Did not destroy cloud machine {name}: {err}"),
            }
        }
    }
}

/// The list `/cloud machines` shows: each machine's state and agent, and
/// the command that destroys each one that may be.
fn machines_note(machines: &[AccountMachine]) -> String {
    if machines.is_empty() {
        return "Your account has no cloud machines.".to_string();
    }
    let mut note = format!("Your cloud machines ({}):", machines.len());
    for machine in machines {
        note.push_str(&format!(
            "\n- {} ({}",
            machine.name,
            state_word(&machine.status)
        ));
        match &machine.agent {
            Some(agent) => {
                let short: String = agent.chars().take(8).collect();
                note.push_str(&format!(", agent {short}"));
            }
            None => note.push_str(", no agent"),
        }
        if machine.held_here {
            note.push_str(", used by this app");
        }
        note.push(')');
        if machine.may_destroy() {
            note.push_str(&format!(
                ": `/cloud destroy-machine {}` destroys it and frees its slot",
                machine.name
            ));
        }
    }
    note
}

fn state_word(status: &MachineStatus) -> &str {
    match status {
        status if status.is_asleep() => "asleep",
        MachineStatus::Creating => "starting",
        other => other.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(name: &str, agent: Option<&str>, held_here: bool) -> AccountMachine {
        AccountMachine {
            name: name.into(),
            status: MachineStatus::Hibernated,
            agent: agent.map(Into::into),
            role: None,
            held_here,
        }
    }

    #[test]
    fn only_a_machine_that_may_be_destroyed_gets_the_command() {
        let note = machines_note(&[
            machine("aura-vm-a", None, false),
            machine("aura-vm-a-1", Some("1a2b3c4d5e6f"), false),
            machine("aura-vm-a-2", None, true),
        ]);
        let lines: Vec<&str> = note.lines().collect();
        assert_eq!(lines[0], "Your cloud machines (3):");
        assert_eq!(
            lines[1],
            "- aura-vm-a (asleep, no agent): `/cloud destroy-machine aura-vm-a` destroys it and frees its slot"
        );
        assert_eq!(lines[2], "- aura-vm-a-1 (asleep, agent 1a2b3c4d)");
        assert_eq!(
            lines[3],
            "- aura-vm-a-2 (asleep, no agent, used by this app)"
        );
        assert_eq!(note.matches("destroy-machine").count(), 1);
    }

    #[test]
    fn an_account_without_machines_says_so() {
        assert_eq!(machines_note(&[]), "Your account has no cloud machines.");
    }
}
