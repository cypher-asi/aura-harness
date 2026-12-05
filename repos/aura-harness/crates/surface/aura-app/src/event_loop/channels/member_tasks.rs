//! The task each channel member works on, as its row and card in MEMBERS
//! show it ([`AgentSummary::task`]): the subject of the assignment it owes
//! a report for and what that assignment asked
//! ([`Inbox::assigned_tasks`]), else the last one it reported finished,
//! marked done ([`Inbox::finished_tasks`]).
//!
//! A member that owes no assignment and finished none (idle, or its last
//! one stopped) has none, and its row and card fall back on its title.
//! Only the inbox's lock is taken, briefly; nothing is read from disk.
//!
//! [`Inbox::assigned_tasks`]: crate::event_loop::inbox::Inbox::assigned_tasks
//! [`Inbox::finished_tasks`]: crate::event_loop::inbox::Inbox::finished_tasks

use super::*;
use aura_ui::member_card::MemberTaskView;

/// Each member's task, by agent, as `(subject, brief)`.
type Tasks = HashMap<AgentId, (String, String)>;

/// Fill the `task` of every listed member of `summaries` that works on
/// an assignment or finished one.
pub(super) fn fill(hub: &AgentHub, summaries: &mut [ChannelSummary]) {
    let assigned = hub.inbox.assigned_tasks();
    let finished = hub.inbox.finished_tasks();
    if !assigned.is_empty() || !finished.is_empty() {
        apply((&assigned, &finished), summaries);
    }
}

/// Set each member's task: the one it is `assigned`, else the one it
/// `finished`, done.
fn apply((assigned, finished): (&Tasks, &Tasks), summaries: &mut [ChannelSummary]) {
    for member in summaries.iter_mut().flat_map(|c| c.members.iter_mut()) {
        let Ok(agent) = AgentId::from_hex(&member.id) else {
            continue;
        };
        let task = (assigned.get(&agent).map(|task| (task, false)))
            .or_else(|| finished.get(&agent).map(|task| (task, true)));
        if let Some(((title, description), done)) = task {
            member.task = Some(MemberTaskView {
                title: title.clone(),
                description: description.clone(),
                done,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str, done: bool) -> MemberTaskView {
        MemberTaskView {
            title: title.into(),
            description: "Fix it.".into(),
            done,
        }
    }

    #[test]
    fn a_member_on_an_assignment_gets_it_one_done_keeps_it_marked_and_the_rest_none() {
        let agents = [1, 2, 3, 4].map(|n| AgentId::new([n; 32]));
        let row = |agent: AgentId| AgentSummary {
            id: agent.to_hex(),
            ..AgentSummary::default()
        };
        let mut members: Vec<AgentSummary> = agents.iter().copied().map(row).collect();
        members.push(AgentSummary::default());
        let mut summaries = vec![ChannelSummary {
            members,
            ..ChannelSummary::default()
        }];
        let pair = |title: &str| (title.to_string(), "Fix it.".to_string());
        let assigned = HashMap::from([(agents[0], pair("Footer")), (agents[2], pair("Header"))]);
        let finished = HashMap::from([(agents[1], pair("Links")), (agents[2], pair("Old"))]);
        apply((&assigned, &finished), &mut summaries);
        let members = &summaries[0].members;
        assert_eq!(members[0].task, Some(task("Footer", false)));
        assert_eq!(members[1].task, Some(task("Links", true)), "done");
        assert_eq!(
            members[2].task,
            Some(task("Header", false)),
            "new work over the finished one"
        );
        assert_eq!(members[3].task, None);
        assert_eq!(members[4].task, None, "a programmed row");
    }
}
