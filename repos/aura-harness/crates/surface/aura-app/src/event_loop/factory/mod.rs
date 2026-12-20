//! The software factory: a channel member plans its task, builds the
//! plan, and ships it into its repo's merge queue, which merges pushes
//! into main one at a time. See `docs/software-factory.md`.
//!
//! - [`flow`]: plan, build, ship, as pure stages.
//! - [`hooks`]: where the event loop applies them.
//! - [`follow_on`]: where an assignment leaves its member's flow.
//! - [`review`]: plan-only work (`/plan`), its plan waiting for the user.
//! - [`observe`]: every push any agent makes, from its tool results.
//! - [`turn`]: what one turn did: the plan it wrote, the pushes it made.
//! - [`service`]: the repos' merge queues and their processors.
//! - [`notes`]: what the queue tells the agents.
//! - [`repos`]: the channels' repos, their coordinators and forges.
//! - [`overlap`]: warning agents whose work changes the same files.
//! - [`runner`]: the cloud runner the queue lands on, behind `AURA_QUEUE_RUNNER`.
//! - [`view`]: a queue as the QUEUE tab shows it.
//! - [`pages`]: how much of its history each QUEUE tab shows.

mod conflicts;
pub(crate) mod flow;
pub(crate) mod follow_on;
pub(crate) mod hooks;
pub(crate) mod live;
pub(crate) mod notes;
pub(crate) mod observe;
pub(crate) mod overlap;
pub(crate) mod pages;
pub(crate) mod plan_row;
pub(crate) mod repos;
pub(crate) mod review;
pub(crate) mod runner;
pub(crate) mod saved;
pub(crate) mod saved_review;
mod scan;
pub(crate) mod service;
pub(crate) mod stall;
pub(crate) mod step_work;
pub(crate) mod turn;
pub(crate) mod view;

pub(crate) use flow::{Flows, Stage};

/// How a channel member works in the factory, in its prompt after its
/// `<channel>` block.
pub(crate) const FACTORY_RULES: &str = "<software_factory>
Every task you are given runs plan, then build, then ship, on its own:
- Your first turn on a new task plans it: research, then write the plan with `create_plan`. Once \
the plan exists it is built right away; nobody approves it, so don't ask whether to start.
- You are never locked in plan mode. When a task needs no plan (it is small and clear, you were \
told to build or ship, or its work is done and only has to be committed or shipped), call \
`exit_plan_mode` and do it in the same turn. Work your coordinator adds to a task you have \
starts in build mode; call `enter_plan_mode` first when it is large or unclear enough to plan.
- A task marked plan only stops after the plan: it waits for the user's review, and is built once the user proceeds, with their edits if they made any.
- Ask a question only when a wrong guess could cause harm, lose data, or leave major \
inconsistencies. Otherwise pick the safe, conventional default, say which in the plan or report, \
and keep going.
- When your task is a design, a doc or a shortlist, settle its open questions yourself: write \
each one with the option you recommend as the decision, in a `Decisions` section the user can \
change later, and end your report with the next step to build, not a question.
- When you start building a task, call `git_start_task` (when you have it) with a few words naming it: it makes \
your own fresh branch (`aura/<task>-<your code>`) off the latest target. Every task gets a new \
branch; never reuse an earlier task's branch.
- When the work is done, call `git_ship`: it commits every change, pulls the merge queue's target \
branch (the channel's target branch, set in its channel settings, else the repo's committed \
`.aura/merge-queue.toml`, else origin's default branch) into your \
branch, pushes your branch and puts it in the merge queue. The queue opens or updates the \
branch's PR, tests it merged with the target and merges it, one at a time. Never push the \
target and never merge a PR yourself. If it fails, the PR stays open with a comment and you are \
told why: fix it on the same branch and ship again.
- If the repo has a `changelog.d/` folder, write your changelog entry as a new file there, named \
after your branch (`changelog.d/<last part of the branch>.md`); never edit CHANGELOG.md. In a \
repo of projects under `repos/`, each project has its own: a change under `repos/<project>/` \
writes its entry in `repos/<project>/changelog.d/`; a change to several, one in each.
- The merge queue lands one entry at a time, in its order: a line saying another agent's work \
changes the same files as yours is for your information, so don't message anyone about who \
lands first. When the queue warns that your merge would conflict, it names the files: pull the \
target, resolve them on your branch and ship again.
- When you start a web app or service the user could review, publish its port with \
`publish_port` and share the link in your report or a message after an update worth looking at.
</software_factory>";

#[cfg(test)]
mod tests {
    #[test]
    fn the_rules_send_changelog_entries_to_fragments() {
        let rules = super::FACTORY_RULES;
        assert!(rules.contains("changelog.d/"), "{rules}");
        assert!(rules.contains("never edit CHANGELOG.md"), "{rules}");
        assert!(rules.contains("repos/<project>/changelog.d/"), "{rules}");
        assert!(
            rules.contains("don't message anyone about who lands first"),
            "{rules}"
        );
        assert!(!rules.contains("send_to_agent"), "{rules}");
        assert!(rules.contains("git_start_task"), "{rules}");
        assert!(rules.contains("never merge a PR yourself"), "{rules}");
        assert!(rules.contains("publish_port"), "{rules}");
        assert!(rules.contains("plan only stops after the plan"), "{rules}");
    }

    #[test]
    fn the_rules_name_the_members_own_way_in_and_out_of_plan_mode() {
        let rules = super::FACTORY_RULES;
        assert!(rules.contains("never locked in plan mode"), "{rules}");
        assert!(rules.contains("`exit_plan_mode`"), "{rules}");
        assert!(rules.contains("`enter_plan_mode`"), "{rules}");
        assert!(rules.contains("starts in build mode"), "{rules}");
    }

    #[test]
    fn a_node_without_git_ship_is_told_its_work_waits_for_the_update() {
        let fallback = super::hooks::ship_prompt(false);
        assert!(
            !fallback.contains("call git"),
            "its commit tools are off: {fallback}"
        );
        assert!(fallback.contains("uncommitted"), "{fallback}");
        assert!(fallback.contains("older aura"), "{fallback}");
        assert!(super::hooks::ship_prompt(true).contains("call git_ship"));
    }

    #[test]
    fn the_rules_have_a_doc_settle_its_own_questions() {
        let rules = super::FACTORY_RULES;
        assert!(
            rules.contains("settle its open questions yourself"),
            "{rules}"
        );
        assert!(rules.contains("in a `Decisions` section"), "{rules}");
        assert!(
            rules.contains("the next step to build, not a question"),
            "{rules}"
        );
    }
}
