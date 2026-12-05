//! The task each channel member works on, as its card in MEMBERS shows it
//! ([`AgentSummary::task`]): the subject of the assignment it owes a
//! report for and what that assignment asked ([`Inbox::assigned_tasks`]).
//!
//! A member that owes no assignment (idle, or done and reported) has
//! none. Only the inbox's lock is taken, briefly; nothing is read from
//! disk.
//!
//! [`Inbox::assigned_tasks`]: crate::event_loop::inbox::Inbox::assigned_tasks

use super::*;
use aura_ui::member_card::MemberTaskView;

/// Fill the `task` of every listed member of `summaries` that works on an
/// assignment.
pub(super) fn fill(hub: &AgentHub, summaries: &mut [ChannelSummary]) {
    let tasks = hub.inbox.assigned_tasks();
    if !tasks.is_empty() {
        apply(&tasks, summaries);
    }
}

/// Set each member's task from `tasks`, keyed by agent.
fn apply(tasks: &HashMap<AgentId, (String, String)>, summaries: &mut [ChannelSummary]) {
    for member in summaries.iter_mut().flat_map(|c| c.members.iter_mut()) {
        let Ok(agent) = AgentId::from_hex(&member.id) else {
            continue;
        };
        if let Some((title, description)) = tasks.get(&agent) {
            member.task = Some(MemberTaskView {
                title: title.clone(),
                description: description.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_on_an_assignment_gets_its_task_and_the_rest_none() {
        let (busy, idle) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
        let row = |agent: AgentId| AgentSummary {
            id: agent.to_hex(),
            ..AgentSummary::default()
        };
        let mut summaries = vec![ChannelSummary {
            members: vec![row(busy), row(idle), AgentSummary::default()],
            ..ChannelSummary::default()
        }];
        let tasks = HashMap::from([(busy, ("Footer".to_string(), "Fix it.".to_string()))]);
        apply(&tasks, &mut summaries);
        let members = &summaries[0].members;
        assert_eq!(
            members[0].task,
            Some(MemberTaskView {
                title: "Footer".into(),
                description: "Fix it.".into(),
            })
        );
        assert_eq!(members[1].task, None);
        assert_eq!(members[2].task, None, "a programmed row");
    }
}
