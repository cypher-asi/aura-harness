//! Release note LLM-call prompts: classifying one change that landed on a
//! repo's target branch for the release feed (`docs/release-feed.md`).
//!
//! The model answers with one JSON object, `{"kind", "title", "summary",
//! "area"}`, which the release feed validates; any other answer falls
//! back to a record made from the changelog fragment.

/// System prompt for the release note call.
pub const RELEASE_NOTE_SYSTEM_PROMPT: &str = "\
You write the release notes of Aura, an app where AI agents build \
software. You are given one change that just landed on the main branch: \
its branch, PR title and body, commit messages, changelog fragments and a \
summary of the files it changed.

Classify it as exactly one kind:
- feature: something new the user can do, or a visible change to what they could do
- fix: something that was broken works now
- perf: the same behavior, faster or lighter
- refactor: code reorganized with no change the user sees
- docs: documentation only
- tests: tests only
- chore: build, CI, dependencies, releases and other upkeep

Write for a user of Aura, not for its developers: say what they can see or \
do now, not which files or functions changed.

Answer with exactly one JSON object and nothing else:
{\"kind\": \"...\", \"title\": \"...\", \"summary\": \"...\", \"area\": \"...\"}
- title: at most 80 characters, no trailing period
- summary: one or two sentences, at most 400 characters
- area: the app or part it touches, in one to three lowercase words \
(chat, channels, merge queue, desktop, terminal, workflows, cloud, ...)";

/// Most characters of each part of the change the prompt carries.
pub const RELEASE_NOTE_PART_CHARS: usize = 3_000;

/// One change, as the release note call is given it. Every part may be
/// empty; the caller reads them from git.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReleaseNoteInput<'a> {
    /// The branch that was merged, when known
    pub branch: &'a str,
    /// The PR's title: its first commit's subject
    pub pr_title: &'a str,
    /// The PR's body: every commit's subject, one per line
    pub pr_body: &'a str,
    /// The commit messages' bodies
    pub commit_bodies: &'a str,
    /// Each changelog fragment the change added: its path and its text
    pub fragments: &'a [(String, String)],
    /// `git diff --stat` of the change
    pub diff_stat: &'a str,
}

/// The user message for the release note call: each part of `input`
/// under its own heading, cut to [`RELEASE_NOTE_PART_CHARS`].
#[must_use]
pub fn release_note_user_prompt(input: &ReleaseNoteInput<'_>) -> String {
    let mut prompt = String::new();
    let mut part = |heading: &str, text: &str| {
        let text = text.trim();
        if !text.is_empty() {
            prompt.push_str(&format!("## {heading}\n{}\n\n", cut(text)));
        }
    };
    part("Branch", input.branch);
    part("PR title", input.pr_title);
    part("PR body", input.pr_body);
    part("Commit messages", input.commit_bodies);
    for (path, text) in input.fragments {
        part(&format!("Changelog fragment {path}"), text);
    }
    part("Files changed", input.diff_stat);
    prompt.push_str("Classify this change and answer with the JSON object.");
    prompt
}

/// `text` cut to [`RELEASE_NOTE_PART_CHARS`] characters, marked when cut.
fn cut(text: &str) -> String {
    match text.char_indices().nth(RELEASE_NOTE_PART_CHARS) {
        Some((at, _)) => format!("{}\n[...]", &text[..at]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_prompt_names_every_kind_and_the_answer_shape() {
        for kind in [
            "feature", "fix", "perf", "refactor", "docs", "tests", "chore",
        ] {
            assert!(
                RELEASE_NOTE_SYSTEM_PROMPT.contains(&format!("- {kind}:")),
                "{kind}"
            );
        }
        assert!(RELEASE_NOTE_SYSTEM_PROMPT.contains("\"summary\""));
    }

    #[test]
    fn the_user_prompt_lists_each_part_and_leaves_empty_ones_out() {
        let fragments = vec![(
            "changelog.d/fix-scroll-rus1.md".to_string(),
            "### Scroll keeps its place".to_string(),
        )];
        let input = ReleaseNoteInput {
            branch: "aura/fix-scroll-rus1",
            pr_title: "Keep the scroll position",
            pr_body: "- Keep the scroll position",
            fragments: &fragments,
            ..ReleaseNoteInput::default()
        };
        let prompt = release_note_user_prompt(&input);
        assert!(prompt.contains("## Branch\naura/fix-scroll-rus1\n"));
        assert!(prompt.contains("## Changelog fragment changelog.d/fix-scroll-rus1.md\n"));
        assert!(!prompt.contains("## Files changed"));
        assert!(!prompt.contains("## Commit messages"));
        assert!(prompt.ends_with("answer with the JSON object."));
    }

    #[test]
    fn a_long_part_is_cut_and_marked() {
        let long = "é".repeat(RELEASE_NOTE_PART_CHARS + 10);
        let input = ReleaseNoteInput {
            diff_stat: &long,
            ..ReleaseNoteInput::default()
        };
        let prompt = release_note_user_prompt(&input);
        assert!(prompt.contains("[...]"));
        assert!(prompt.chars().count() < RELEASE_NOTE_PART_CHARS + 200);
    }
}
