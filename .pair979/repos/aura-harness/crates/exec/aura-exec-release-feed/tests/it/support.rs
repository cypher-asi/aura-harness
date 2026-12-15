//! What the release feed's tests share: a git repo with landings, a
//! stubbed model and a feed over a temporary store.

use async_trait::async_trait;
use aura_exec_release_feed::feed::OnChange;
use aura_exec_release_feed::{
    ClassifyError, FeedRepo, LandingClassifier, Limits, ReleaseFeed, ReleaseRecord,
};
use aura_store_db::release_feed::ReleaseFeedStore;
use aura_store_db::RocksStore;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use tokio::sync::mpsc;

/// A valid answer of the stubbed model.
pub const FEATURE_REPLY: &str = r#"{"kind":"feature","title":"Workflows run on a schedule","summary":"A workflow can start itself at set times.","area":"workflows"}"#;

/// What the stubbed model does when asked.
#[derive(Debug, Clone)]
pub enum Reply {
    /// Answers this text
    Text(String),
    /// Fails
    Fail,
    /// Never answers in time
    Hang,
}

/// A model that gives its scripted replies in order, then the last one
/// again, and counts its calls.
pub struct StubModel {
    replies: Mutex<VecDeque<Reply>>,
    last: Mutex<Reply>,
    pub calls: AtomicUsize,
}

impl StubModel {
    pub fn new(replies: Vec<Reply>) -> Arc<Self> {
        let last = replies.last().cloned().unwrap_or(Reply::Fail);
        Arc::new(Self {
            replies: Mutex::new(replies.into()),
            last: Mutex::new(last),
            calls: AtomicUsize::new(0),
        })
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LandingClassifier for StubModel {
    async fn ask(&self, system: &str, user: String) -> Result<String, ClassifyError> {
        assert!(system.contains("release notes"));
        assert!(user.contains("JSON object"));
        self.calls.fetch_add(1, Ordering::SeqCst);
        let reply = self.replies.lock().unwrap().pop_front();
        let reply = reply.unwrap_or_else(|| self.last.lock().unwrap().clone());
        match reply {
            Reply::Text(text) => Ok(text),
            Reply::Fail => Err(ClassifyError::Unavailable("down".to_string())),
            Reply::Hang => {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Err(ClassifyError::Unavailable("late".to_string()))
            }
        }
    }

    fn model(&self) -> String {
        "stub-haiku".to_string()
    }
}

/// A repo whose `main` the tests land changes on.
pub struct Repo {
    pub dir: TempDir,
}

impl Repo {
    pub fn new() -> Self {
        let repo = Self {
            dir: TempDir::new().unwrap(),
        };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.write("README.md", "hello\n");
        repo.commit("Initial commit");
        repo
    }

    pub fn top(&self) -> &Path {
        self.dir.path()
    }

    pub fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@aura.local"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(self.top())
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    pub fn write(&self, path: &str, text: &str) {
        let file = self.top().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    pub fn commit(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// Branch `branch` off `main` with one commit `subject` that changes
    /// `files`, then merge it into `main` with `message`. Returns the
    /// merge commit.
    pub fn land(
        &self,
        branch: &str,
        subject: &str,
        files: &[(&str, &str)],
        message: &str,
    ) -> String {
        self.git(&["checkout", "-q", "-b", branch, "main"]);
        for (path, text) in files {
            self.write(path, text);
        }
        self.commit(subject);
        self.git(&["checkout", "-q", "main"]);
        self.git(&["merge", "-q", "--no-ff", "-m", message, branch]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// Land `branch` as the merge queue does, as entry `entry`.
    pub fn land_queued(&self, branch: &str, entry: &str, fragment: Option<&str>) -> String {
        let name = branch.rsplit('/').next().unwrap();
        let mut files = vec![("crates/ui/aura-ui/src/lib.rs", "pub fn x() {}\n")];
        let path = format!("changelog.d/{name}.md");
        if let Some(text) = fragment {
            files.push((path.as_str(), text));
        }
        let message = format!(
            "Merge {branch} ({entry}) through the merge queue\n\nAura-Queue-Entry: {entry} {branch} 0123abcd"
        );
        self.land(branch, &format!("Work on {name}"), &files, &message)
    }
}

/// A feed over a temporary store, and the records it told of.
pub struct Fixture {
    pub feed: Arc<ReleaseFeed>,
    pub store: ReleaseFeedStore,
    pub model: Arc<StubModel>,
    pub changes: mpsc::UnboundedReceiver<ReleaseRecord>,
    _db: TempDir,
}

pub fn fixture(repo: &Repo, model: Arc<StubModel>, limits: Limits) -> Fixture {
    let db = TempDir::new().unwrap();
    let rocks = RocksStore::open(db.path(), false).unwrap();
    let store = ReleaseFeedStore::for_store(&rocks);
    let (sender, changes) = mpsc::unbounded_channel();
    let on_change: OnChange = Arc::new(move |record: &ReleaseRecord| {
        let _ = sender.send(record.clone());
    });
    let repo = FeedRepo {
        top: PathBuf::from(repo.top()),
        name: "test-repo".to_string(),
        target: "main".to_string(),
    };
    let classifier: Arc<dyn LandingClassifier> = model.clone();
    let feed = ReleaseFeed::new(store.clone(), classifier, repo, on_change, limits);
    Fixture {
        feed: Arc::new(feed),
        store,
        model,
        changes,
        _db: db,
    }
}

/// Limits that fail a hung model fast.
pub fn quick() -> Limits {
    Limits {
        model: Duration::from_millis(200),
        ..Limits::default()
    }
}

impl Fixture {
    /// The next record the feed told of.
    pub async fn next_change(&mut self) -> ReleaseRecord {
        tokio::time::timeout(Duration::from_secs(20), self.changes.recv())
            .await
            .expect("a record in time")
            .expect("the feed is open")
    }
}

pub const FIX_FRAGMENT: &str =
    "### Scroll keeps its place\n\n##### Fixed\n\n- The chat no longer jumps to the top. Even on resize.\n";

/// A queue entry of `branch` as `entry`, finished with `status`, merged
/// as `merged`, through PR `pr`.
pub fn entry(
    entry: &str,
    branch: &str,
    status: aura_exec_merge_queue::MergeStatus,
    merged: &str,
) -> aura_exec_merge_queue::MergeEntry {
    let json = serde_json::json!({
        "id": entry,
        "branch": branch,
        "head": "0123abcd",
        "status": "queued",
        "enqueued_at": "2026-12-06T02:00:00Z",
        "finished_at": "2026-12-06T02:30:42Z",
        "pr": { "number": 812, "url": "https://github.com/o/r/pull/812" },
    });
    let mut entry: aura_exec_merge_queue::MergeEntry = serde_json::from_value(json).unwrap();
    entry.status = status;
    entry.merged = Some(merged.to_string());
    entry
}
