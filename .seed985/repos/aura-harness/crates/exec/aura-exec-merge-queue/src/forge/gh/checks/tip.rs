//! How one check ended on one commit ([`Forge::commit_check`]): the
//! target's tip, read when that check failed on an entry. Its latest
//! check runs and its commit statuses so named count, whatever PR they
//! ran for (a push to the target runs CI for none), and no check suite,
//! as for a required check on a PR.
//!
//! [`Forge::commit_check`]: crate::forge::Forge::commit_check

use super::{collect_runs, collect_statuses, Counted, Runs, Statuses};
use crate::forge::{CheckGate, ForgeError, GhForge, RevisionChecks};
use std::collections::BTreeSet;

impl GhForge {
    /// How check `name` ended on commit `sha`, within the forge's time
    /// limit.
    pub(in crate::forge) async fn read_commit_check(
        &self,
        sha: &str,
        name: &str,
    ) -> Result<RevisionChecks, ForgeError> {
        tokio::time::timeout(self.timeout, self.commit_check_of(sha, name))
            .await
            .map_err(|_| ForgeError::Unavailable("reading a GitHub check timed out".into()))?
    }

    async fn commit_check_of(&self, sha: &str, name: &str) -> Result<RevisionChecks, ForgeError> {
        if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ForgeError::Failed("invalid GitHub commit SHA".into()));
        }
        let gate = CheckGate::Required(BTreeSet::from([name.to_string()]));
        let mut counted = Counted::new(&gate);
        let runs = self
            .pages(
                &format!("commits/{sha}/check-runs?filter=latest"),
                |p: Runs| (p.total_count, p.check_runs),
            )
            .await?;
        let statuses = self
            .pages(&format!("commits/{sha}/status"), |p: Statuses| {
                (p.total_count, p.statuses)
            })
            .await?;
        let mut result = RevisionChecks::Empty;
        collect_runs(None, runs, &mut counted, &mut result)?;
        collect_statuses(statuses, &mut counted, &mut result)?;
        Ok(result)
    }
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::forge::{Forge, RepoSlug};
    use serde_json::json;

    /// A `gh` answering the tip's check runs from its file `runs` and its
    /// statuses from `statuses`.
    fn forge_of(dir: &std::path::Path, tip: &str) -> GhForge {
        let program = dir.join("gh");
        let script = format!(
            r#"#!/bin/sh
cd "$(dirname "$0")" || exit 1
case "$4" in
'repos/o/r/commits/{tip}/check-runs?filter=latest&per_page=100&page=1') cat runs ;;
'repos/o/r/commits/{tip}/status?per_page=100&page=1') cat statuses ;;
*) exit 1 ;;
esac
"#
        );
        aura_core_types::test_support::write_executable(&program, &script).unwrap();
        GhForge::new(RepoSlug::from_remote_url("https://github.com/o/r").unwrap())
            .with_program(program)
    }

    #[tokio::test]
    async fn the_tips_check_is_read_by_name_whatever_pr_it_ran_for() {
        let dir = tempfile::tempdir().unwrap();
        let tip = "5".repeat(40);
        let forge = forge_of(dir.path(), &tip);
        let run = |id: u64, name: &str, conclusion: &str| {
            json!({"id":id,"check_suite":{"id":1},"name":name,"status":"completed",
                "conclusion":conclusion,"pull_requests":[{"number":3}]})
        };
        let runs = json!([run(1, "cargo test", "failure"), run(2, "lint", "success")]);
        let page = json!({"total_count":2,"check_runs":runs});
        std::fs::write(dir.path().join("runs"), page.to_string()).unwrap();
        let red = json!({"context":"deploy","state":"error"});
        let page = json!({"total_count":1,"statuses":[red]});
        std::fs::write(dir.path().join("statuses"), page.to_string()).unwrap();
        let read = |name: &'static str| {
            let (forge, tip) = (forge.clone(), tip.clone());
            async move { forge.commit_check(&tip, name).await.unwrap() }
        };
        assert_eq!(
            read("cargo test").await,
            RevisionChecks::Failed("cargo test: failure".into())
        );
        assert_eq!(read("lint").await, RevisionChecks::Passed);
        assert_eq!(
            read("deploy").await,
            RevisionChecks::Failed("deploy: error".into())
        );
        assert_eq!(
            read("security").await,
            RevisionChecks::Empty,
            "none so named"
        );
    }

    #[tokio::test]
    async fn a_tip_that_is_no_commit_sha_is_never_read() {
        let dir = tempfile::tempdir().unwrap();
        let forge = forge_of(dir.path(), &"5".repeat(40));
        let read = forge.commit_check("main", "cargo test").await;
        assert!(matches!(read, Err(ForgeError::Failed(_))), "{read:?}");
    }
}
