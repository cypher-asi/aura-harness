//! A kept machine's checkpoint for a member not placed in the cloud: its
//! origin is checked against the recipient project's repository, by its
//! saved GitHub repository ID when there is one, before anything pushes
//! (`docs/repository-rename.md`).

use super::kept::{kept_name, left_with};
use super::*;
use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed, Report, Saved};
use std::time::Duration;

const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);
const LIMIT: Duration = Duration::from_secs(30);
const EXAMPLE: &str = "https://github.com/acme/example.git";
const RENAMED: &str = "https://github.com/acme/renamed.git";
const OTHER: &str = "https://github.com/acme/other.git";

/// A kept machine whose workspace is a local clone, a recipient that
/// isn't placed in the cloud, and its project folder here.
struct Fixture {
    hub: Arc<CloudHub>,
    kept: String,
    into: AgentId,
    project: PathBuf,
    workspace: PathBuf,
    /// Written by the stand-in `aura node checkpoint`: it ran, so it pushed.
    pushed: PathBuf,
    _dirs: [tempfile::TempDir; 2],
}

impl Fixture {
    /// The recipient's project has origin [`EXAMPLE`]; the kept machine's
    /// workspace has `origin`.
    async fn new(origin: &str) -> Self {
        let (hub, fake, home, _agent) = left_with(MachineEnd::Keep(WEEK)).await;
        let kept = kept_name(&fake);
        let dir = tempfile::tempdir().expect("tempdir");
        let project = dir.path().join("project");
        let workspace = dir.path().join("workspace");
        test_git(dir.path(), &["init", "-q", "-b", "main", "project"]);
        test_git(&project, &["remote", "add", "origin", EXAMPLE]);
        test_git(dir.path(), &["init", "-q", "-b", "main", "workspace"]);
        test_git(&workspace, &["remote", "add", "origin", origin]);
        let into = AgentId::generate();
        let pushed = dir.path().join("pushed");
        fake.on_exec(kept_runner(&workspace, &pushed, into));
        Self {
            hub,
            kept,
            into,
            project,
            workspace,
            pushed,
            _dirs: [home, dir],
        }
    }

    async fn checkpoint(&self) -> Result<Saved, Failed> {
        self.hub
            .checkpoint_kept(&KeptCheckpoint {
                machine: &self.kept,
                into: self.into,
                project_dir: &self.project,
                max_mb: 100,
                timeout: LIMIT,
            })
            .await
    }

    fn origin(&self) -> String {
        test_git(&self.workspace, &["remote", "get-url", "origin"])
    }

    fn took_pushed(&self) -> bool {
        std::fs::remove_file(&self.pushed).is_ok()
    }

    /// Save GitHub ID 42 for the project's repository, then rename it to
    /// `acme/renamed` as Info → Project's edit does.
    async fn pin_and_rename(&self) {
        let original = RepoRef::from_remote(EXAMPLE).unwrap();
        let renamed = RepoRef::from_remote(RENAMED).unwrap();
        let tokens = Arc::new(crate::github::FakeRepoTokens::new("fixture"));
        tokens.install_id(&original, 42, "fixture", now_ms() + 3_600_000);
        tokens.install_id(&renamed, 42, "fixture", now_ms() + 3_600_000);
        self.hub.set_repo_tokens(Some(tokens));
        self.hub.repo_sync().ensure(&original).await.expect("pin");
        let binding = self
            .hub
            .refresh_project_repository(&original, &renamed, None)
            .await
            .expect("rename");
        assert_eq!((binding.id, binding.canonical), (42, renamed));
    }
}

/// The kept machine: every command runs in `workspace` as a login shell
/// would, with `aura node checkpoint` replaced by a stand-in that marks
/// `pushed` and reports a save.
fn kept_runner(workspace: &Path, pushed: &Path, into: AgentId) -> crate::fake::ExecHandler {
    let report = workspace.with_file_name("report");
    let saved = Saved {
        sha: "c".repeat(40),
        branch: "main".into(),
        ..Saved::default()
    };
    std::fs::write(&report, Report::Saved(saved).line()).unwrap();
    let checkpoint = format!(
        "/usr/local/bin/aura node checkpoint --member {} --max-mb 100",
        into.to_hex()
    );
    let stand_in = format!("touch '{}' && cat '{}'", pushed.display(), report.display());
    let workspace = workspace.to_owned();
    Arc::new(move |_, command, _| {
        let command = command
            .replace("cd \"/workspace\"", "cd \"$PWD\"")
            .replace("cd '/workspace'", "cd \"$PWD\"")
            .replace(&checkpoint, &stand_in);
        let out = std::process::Command::new("sh")
            .args(["-c", &command])
            .current_dir(&workspace)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        crate::ExecOutput {
            exit_code: out.status.code().unwrap_or(-1),
            stdout: out.stdout,
            stderr: out.stderr,
        }
    })
}

#[tokio::test]
async fn without_a_saved_id_the_origin_must_be_the_projects_repository() {
    let fixture = Fixture::new(EXAMPLE).await;
    fixture.checkpoint().await.expect("same repository");
    assert!(fixture.took_pushed());

    test_git(&fixture.workspace, &["remote", "set-url", "origin", OTHER]);
    let refused = fixture.checkpoint().await.expect_err("another repository");
    assert_eq!(refused.kind, FailKind::Other);
    assert!(
        refused.message.contains("verified GitHub repository"),
        "{}",
        refused.message
    );
    assert!(!fixture.took_pushed(), "nothing ran past the check");
}

#[tokio::test]
async fn with_a_saved_id_an_origin_at_its_current_name_pushes() {
    let fixture = Fixture::new(RENAMED).await;
    fixture.pin_and_rename().await;
    fixture.checkpoint().await.expect("the pinned repository");
    assert!(fixture.took_pushed());
    assert_eq!(fixture.origin(), RENAMED);
}

#[tokio::test]
async fn with_a_saved_id_an_origin_at_an_earlier_verified_name_moves_then_pushes() {
    let fixture = Fixture::new(EXAMPLE).await;
    fixture.pin_and_rename().await;
    fixture.checkpoint().await.expect("the pinned repository");
    assert!(fixture.took_pushed());
    assert_eq!(fixture.origin(), RENAMED, "given the verified name");
}

#[tokio::test]
async fn with_a_saved_id_another_repository_is_refused_and_left_alone() {
    let fixture = Fixture::new(OTHER).await;
    fixture.pin_and_rename().await;
    let refused = fixture.checkpoint().await.expect_err("another repository");
    assert_eq!(refused.kind, FailKind::Other);
    assert!(
        refused.message.contains("GitHub repository ID 42"),
        "{}",
        refused.message
    );
    assert!(!fixture.took_pushed(), "nothing ran past the check");
    assert_eq!(fixture.origin(), OTHER, "never overwritten");
}

#[tokio::test]
async fn with_a_saved_id_a_push_url_elsewhere_is_refused() {
    let fixture = Fixture::new(RENAMED).await;
    fixture.pin_and_rename().await;
    let args = ["remote", "set-url", "--push", "origin", OTHER];
    test_git(&fixture.workspace, &args);
    let refused = fixture.checkpoint().await.expect_err("pushes elsewhere");
    assert_eq!(refused.kind, FailKind::Other);
    assert!(!fixture.took_pushed(), "nothing ran past the check");
}
