/// Match the credential named in GitHub's refusal, not the checkout mode,
/// remote URL, or a workflow path mentioned elsewhere in stderr.
pub(super) fn workflow_rejection_hint(stderr: &str) -> Option<&'static str> {
    stderr.lines().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        let (_, refusal) = lower.split_once("refusing to allow ")?;
        let (kind, detail) = refusal.split_once(" to create or update workflow ")?;
        let (_, required) = detail.split_once(" without ")?;
        match (kind, required.trim_end_matches(')')) {
            ("a github app", "`workflows` permission") => Some(
                "GitHub rejected the workflow update for a GitHub App: the token has no Workflows \
                 write for this repository. The hub asks for it on every mint, and GitHub grants it \
                 once the App has Workflows read and write and the installation covering this \
                 repository has accepted that permission on GitHub. The next token minted after \
                 that has it: restarting Aura mints one at once, else it comes within 30 minutes. \
                 The hub token mint logs show workflows_effective for each token.",
            ),
            ("an oauth app", "`workflow` scope") => Some(
                "GitHub rejected the workflow update for an OAuth App. Ask the operator to verify \
                 the workflow scope of the OAuth authorization used for this remote.",
            ),
            ("a personal access token", "`workflow` scope" | "`workflows` permission") => Some(
                "GitHub rejected the workflow update for a Personal Access Token (PAT). Ask the \
                 operator to verify the credential selected for this remote without printing it: \
                 check workflow scope for a classic PAT or Workflows write access for a fine-grained PAT.",
            ),
            _ => None,
        }
    })
}

#[cfg(test)]
mod workflow_rejection_tests {
    use super::super::{FailedAttempt, GitToolError, NextStep};
    use super::workflow_rejection_hint;

    #[test]
    fn explicit_workflow_rejection_stops_retries_and_uses_reported_kind() {
        for (kind, requirement, expected) in [
            (
                "a GitHub App",
                "`workflows` permission",
                "hub token mint logs",
            ),
            ("a Personal Access Token", "`workflow` scope", "classic PAT"),
            (
                "a Personal Access Token",
                "`workflows` permission",
                "fine-grained PAT",
            ),
            ("an OAuth App", "`workflow` scope", "OAuth authorization"),
        ] {
            for cloud in [false, true] {
                let attempt = FailedAttempt {
                    remote: "origin",
                    branch: "work",
                    attempt: 0,
                    attempts: 2,
                    cloud,
                };
                let err = GitToolError::NonZeroExit {
                    op: "push",
                    exit_code: 1,
                    stderr: format!("RPC failed\n! [remote rejected] HEAD -> work (refusing to allow {kind} to create or update workflow `.github/workflows/test.yml` without {requirement})\nhttps://secret@example.org"),
                };
                let NextStep::GiveUp(GitToolError::WorkflowRejected(hint)) = attempt.next_step(err)
                else {
                    panic!("expected a permanent workflow rejection for {kind}");
                };
                assert!(hint.contains(expected));
                assert_eq!(hint.contains("hub"), kind == "a GitHub App");
                assert!(!hint.contains("secret"));
            }
        }
    }

    #[test]
    fn unrelated_errors_do_not_get_workflow_rejection_hints() {
        for stderr in [
            "remote: Permission denied (403) for .github/workflows/test.yml",
            "! [remote rejected] HEAD -> work (protected branch hook declined)",
            "refusing to allow a GitHub App to create or update workflow `test.yml`\nwithout `workflows` permission",
            "refusing to allow a GitHub App to create or update workflow `test.yml` without review",
        ] {
            assert_eq!(workflow_rejection_hint(stderr), None, "{stderr}");
        }
    }
}
