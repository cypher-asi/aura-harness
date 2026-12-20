//! `<plan_mode>` section, appended to a turn's system prompt while the
//! session runs in plan mode.
//!
//! The kernel's mode gate already denies code edits in plan mode; this
//! tells the model why, and what it should produce instead: a plan
//! written with `create_plan`, which the user reviews and has built, or
//! which is built right after the turn, as [`Build`] says.

/// Who has the plan a plan-mode turn writes built, which is how the turn
/// ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Build {
    /// The user, once happy with it: the turn ends saying how.
    #[default]
    WhenAsked,
    /// Nobody: it is built right after the turn, with no approval, so
    /// the turn asks a question only when a wrong guess would do harm.
    RightAway,
    /// The user, who reviews it first (`/plan` in a channel): the turn
    /// ends with the plan, and asks only when a wrong guess would do harm.
    AfterReview,
}

/// What the model can't do in plan mode, and how it starts.
const RESEARCH: &str = "\
- You cannot edit code, run mutating commands or start agents; such tool calls are denied. Do not try to work around this.
- Investigate first: read files, search the code and run read-only commands until you understand what has to change.";

/// How the model writes the plan, and revises it.
const WRITING: &str = "\
- When you are ready, call `create_plan` with a short name, a one or two sentence overview, the plan in Markdown, and ordered todos. Cite the files to change and the key code; keep it proportional to the task.
- Write the plan as a short document a person reads from top to bottom, not a checklist. The tool adds the title, overview and todo checklist, so start the body with `##` sections whose headings say what the section is about (for example \"How it works today\", \"Phase 1: Measure first\", \"What could go wrong\") rather than generic labels. Open with a paragraph of context, then write plain sentences in short paragraphs. Use a bullet list for steps or parallel items, each bullet a full sentence. Use `inline code` only for what the reader would type or search for: file paths, commands, and names of functions, types and settings; write everything else as ordinary text. Bold a key phrase sparingly. Add a fenced code block with a language tag only when the exact code matters, a table only to compare several items across the same columns, and a mermaid diagram when a flow is easier to see than to read. Keep each todo one short line.
- To revise a plan after feedback, call `create_plan` again with `path` set to the existing plan.";

/// The way out of plan mode an agent that can leave it on its own
/// (`exit_plan_mode`) is told of, for a plan built as `build` says. The
/// agent is never locked in, but it leaves a plan the user asked to
/// review only when told to.
const fn way_out(build: Build) -> &'static str {
    match build {
        Build::WhenAsked => "- You can leave plan mode yourself with `exit_plan_mode`. Do so only when the user tells you to build or to leave plan mode, not on your own.",
        Build::RightAway => "- If the task needs no plan (it is small and clear, you were told to build or ship, or its work is done and only has to be committed or shipped), call `exit_plan_mode` and do it in this turn instead of writing a plan.",
        Build::AfterReview => "- You can leave plan mode with `exit_plan_mode`, but not on your own while the user reviews: only once the user or your coordinator tells you to build.",
    }
}

/// Render the plan-mode section for a plan built as `build` says, wrapped
/// in its envelope. `own_way_out`: the agent has `exit_plan_mode`, so the
/// section says when to call it ([`way_out`]).
#[must_use]
pub fn render(build: Build, own_way_out: bool) -> String {
    let (wants, questions, ending) = match build {
        Build::WhenAsked => (
            "The user wants a plan before any change is made.",
            "- If the request is ambiguous or has several reasonable implementations that change the plan, ask the user one or two short questions and stop, instead of guessing.",
            "- After writing the plan, summarize it in a few sentences and tell the user to say \"implement\" (or run /build) when they are happy with it, or /plan to leave plan mode without building. Do not start implementing.",
        ),
        Build::RightAway => (
            "The task is planned before any change is made, and the plan is built right after this turn, with nobody to approve it.",
            "- Ask a question, and stop, only when a wrong guess could cause harm, lose data or leave major inconsistencies. Otherwise pick the safe, conventional default, say which in the plan, and keep going.",
            "- After writing the plan, summarize it in a few sentences and end your turn: the build starts on its own. Do not ask the user to approve the plan or to start the build, and do not start implementing.",
        ),
        Build::AfterReview => (
            "The task is plan only: the plan goes to the user for review, and is built only once they approve it, possibly with edits.",
            "- Ask a question, and stop, only when a wrong guess could cause harm, lose data or leave major inconsistencies. Otherwise pick the safe, conventional default and name it in the plan, where the user reviews it.",
            "- After writing the plan, summarize it in a few sentences and end your turn: the user reviews it in the channel and proceeds or cancels there. Do not start implementing.",
        ),
    };
    let leaving = if own_way_out {
        format!("\n{}", way_out(build))
    } else {
        String::new()
    };
    format!(
        "<plan_mode>\nThe session is in plan mode. {wants}\n{RESEARCH}\n{questions}\n{WRITING}\n{ending}{leaving}\n</plan_mode>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: [Build; 3] = [Build::WhenAsked, Build::RightAway, Build::AfterReview];

    #[test]
    fn render_returns_envelope_naming_the_plan_tool() {
        for build in BOTH {
            let out = render(build, false);
            assert!(out.starts_with("<plan_mode>\n"));
            assert!(out.ends_with("\n</plan_mode>"));
            assert!(out.contains("create_plan"));
        }
        let out = render(Build::WhenAsked, false);
        assert!(out.contains("/build"));
        assert!(out.contains("/plan"));
    }

    #[test]
    fn a_plan_built_right_away_asks_nobody_to_start_it() {
        let out = render(Build::RightAway, false);
        assert!(out.contains("with nobody to approve it"), "{out}");
        assert!(out.contains("Do not ask the user to approve the plan or to start the build"));
        for handed_over in [
            "\"implement\"",
            "/build",
            "/plan to leave",
            "The user wants",
        ] {
            assert!(!out.contains(handed_over), "{handed_over}: {out}");
        }
    }

    #[test]
    fn a_plan_for_review_waits_for_the_user_and_is_not_built() {
        let out = render(Build::AfterReview, false);
        assert!(out.contains("plan only"), "{out}");
        assert!(out.contains("Do not start implementing"), "{out}");
        assert!(
            !out.contains("/build"),
            "the user proceeds in the channel: {out}"
        );
        assert!(!out.contains("the build starts on its own"), "{out}");
    }

    #[test]
    fn only_an_agent_with_its_own_way_out_is_told_of_it() {
        for build in BOTH {
            assert!(
                !render(build, false).contains("exit_plan_mode"),
                "{build:?}"
            );
            let out = render(build, true);
            assert!(out.contains("`exit_plan_mode`"), "{build:?}: {out}");
            assert!(out.ends_with("\n</plan_mode>"), "{build:?}");
        }
        let built = render(Build::RightAway, true);
        assert!(built.contains("If the task needs no plan"), "{built}");
        for reviewed in [Build::WhenAsked, Build::AfterReview] {
            let out = render(reviewed, true);
            assert!(out.contains("not on your own"), "{reviewed:?}: {out}");
        }
    }

    #[test]
    fn render_asks_for_a_readable_document_with_sparing_code() {
        for build in BOTH {
            let out = render(build, false);
            assert!(out.contains("short document a person reads from top to bottom"));
            assert!(out.contains("`inline code` only for what the reader would type or search for"));
            assert!(
                !out.contains("Approach, Files to change, Risks"),
                "generic section labels invite checklist-style plans"
            );
        }
    }
}
