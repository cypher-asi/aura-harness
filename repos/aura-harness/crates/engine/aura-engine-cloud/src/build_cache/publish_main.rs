//! An explicitly dedicated provider only builds green merges. It does not
//! serve arbitrary build requests or adopt entries from the requests lane.
use super::super::{capability, is_build_id, jail::Jail, provider, sha256_hex, store, BuildOrigin};
use super::{git, BuildRecord, Publisher, Tick};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

const REPO: &str = "cypher-asi/aura-harness";
const REPO_ID: u64 = 1_127_937_869;
const WORKFLOW: u64 = 263_854_767;
const DIR: &str = "repos/aura-harness";
const POLL: Duration = Duration::from_secs(240);
const RECEIPT: &str = "main-v1.json";

#[derive(Default, Debug)]
pub(super) struct Channel {
    pub(super) enabled: bool,
    last: Mutex<Option<Instant>>,
}

impl Channel {
    pub(super) fn for_provider(publisher: &Publisher) -> Self {
        let enabled = publisher.jail == Jail::system()
            && Path::new(provider::PROVIDER_HOME)
                .join("follow-main-v1")
                .is_file();
        Self {
            enabled,
            last: Mutex::default(),
        }
    }

    pub(super) async fn tick(&self, publisher: &Publisher) -> Tick {
        {
            let mut last = self.last.lock();
            if last.is_some_and(|t| t.elapsed() < POLL) {
                return Tick::Idle;
            }
            *last = Some(Instant::now());
        }
        match self.promote(publisher).await {
            Ok(tick) => tick,
            Err(reason) => Tick::Failed(reason.into()),
        }
    }

    async fn promote(&self, publisher: &Publisher) -> Result<Tick, &'static str> {
        let spec = &publisher.spec;
        let holder = spec
            .owner
            .strip_prefix("provider:")
            .ok_or("not a provider")?;
        if spec != &provider::provider_spec(holder, REPO) {
            return Err("unexpected main provider spec");
        }
        let repo = &spec.repo;
        let remote = git(repo, &["remote", "get-url", "origin"])
            .await
            .map_err(|_| "no origin")?;
        if remote.trim_end_matches(".git") != format!("https://github.com/{REPO}") {
            return Err("unexpected main provider origin");
        }
        let dir = Path::new(provider::PROVIDER_HOME);
        let tip = eligible(repo).await.ok_or("no eligible main merge")?;
        if publisher.tried.lock().as_ref() == Some(&tip) || !advances(repo, dir, &tip).await? {
            return Ok(Tick::Idle);
        }
        // Always build in the isolated tips lane, even if an on-demand
        // build happens to name the exact same source revision.
        let tick = publisher.publish_tip(&tip, "main", DIR).await;
        if let Tick::Published(record) = &tick {
            let store = publisher.store();
            let (record, holder) = (record.clone(), holder.to_owned());
            tokio::task::spawn_blocking(move || promote_record(&store, &record, &holder, dir))
                .await
                .map_err(|_| "release check interrupted")??;
            *publisher.tried.lock() = Some(tip);
        }
        Ok(tick)
    }
}

// Re-runs and incomplete CI results must not roll back a published build,
// including on the first tick after a provider restart.
async fn advances(repo: &Path, dir: &Path, tip: &str) -> Result<bool, &'static str> {
    let bytes = match std::fs::read(dir.join(RECEIPT)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(true),
        Err(_) => return Err("unreadable previous receipt"),
    };
    let previous: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid previous receipt")?;
    let sha = previous["commit"]
        .as_str()
        .filter(|s| s.len() == 40 && super::super::key::is_commit(s))
        .ok_or("invalid previous commit")?;
    if sha == tip {
        return Ok(false);
    }
    git(repo, &["merge-base", "--is-ancestor", sha, tip])
        .await
        .map_err(|_| "main promotion would regress")?;
    Ok(true)
}

// Public metadata only. No GitHub credential, redirects, device-selected
// repository or callback. Check the exact main push, not a PR head check.
async fn get(client: &reqwest::Client, endpoint: &str) -> Option<Value> {
    let url = format!("https://api.github.com/repos/{REPO}/{endpoint}");
    let mut response = client.get(url).send().await.ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).ok()
}

fn green(run: &Value, sha: &str) -> bool {
    run["workflow_id"] == WORKFLOW
        && run["path"] == ".github/workflows/ci.yml"
        && run["repository"]["id"] == REPO_ID
        && run["head_repository"]["id"] == REPO_ID
        && run["head_sha"] == sha
        && run["head_branch"] == "main"
        && run["event"] == "push"
        && run["status"] == "completed"
        && run["conclusion"] == "success"
}

fn merged(pulls: &Value, sha: &str) -> bool {
    pulls.as_array().is_some_and(|items| {
        items.iter().any(|pr| {
            pr["base"]["repo"]["id"] == REPO_ID
                && pr["base"]["ref"] == "main"
                && pr["merged_at"].is_string()
                && pr["merge_commit_sha"] == sha
        })
    })
}

async fn eligible(repo: &Path) -> Option<String> {
    let history = git(
        repo,
        &[
            "rev-list",
            "--first-parent",
            "-100",
            "refs/remotes/origin/main",
        ],
    )
    .await
    .ok()?;
    let client = reqwest::Client::builder()
        .user_agent("aura-main-provider")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .ok()?;
    let data = get(
        &client,
        "actions/workflows/ci.yml/runs?event=push&branch=main&per_page=30",
    )
    .await?;
    let runs = data["workflow_runs"].as_array()?;
    // Bound GitHub requests even on a long series of unassociated pushes.
    for sha in history
        .lines()
        .filter(|sha| {
            sha.len() == 40
                && super::super::key::is_commit(sha)
                && runs
                    .iter()
                    .find(|run| run["head_sha"] == *sha)
                    .is_some_and(|run| green(run, sha))
        })
        .take(2)
    {
        if merged(&get(&client, &format!("commits/{sha}/pulls")).await?, sha) {
            return Some(sha.to_owned());
        }
    }
    None
}

fn promote_record(
    cache: &super::CacheStore,
    record: &BuildRecord,
    holder: &str,
    dir: &Path,
) -> Result<(), &'static str> {
    if record.origin != BuildOrigin::Published
        || record.delta.is_some()
        || record.dir != DIR
        || !is_build_id(&record.build)
        || !super::super::attest::is_attested(cache.attest_key(), record)
        || cache
            .attested()
            .get(&record.build)
            .is_none_or(|r| r.attestation != record.attestation)
    {
        return Err("not an attested tip");
    }
    let path = cache.packed_path(&record.build);
    if record.packed_size > 512 * 1024 * 1024
        || std::fs::metadata(&path).map_err(|_| "build missing")?.len() != record.packed_size
    {
        return Err("invalid packed size");
    }
    let packed = std::fs::read(path).map_err(|_| "build missing")?;
    let bytes = store::unpack(&packed, 512 * 1024 * 1024).map_err(|_| "invalid packed build")?;
    if bytes.is_empty()
        || bytes.len() as u64 != record.size
        || crate::fleet::build_digest(&bytes) != record.build
        || sha256_hex(&bytes) != record.sha256
    {
        return Err("artifact digest mismatch");
    }
    let receipt = json!({
        "protocol": aura_core_protocol::cloud::NODE_PROTOCOL, "repository_id":REPO_ID,
        "target":"main", "commit":record.commit, "holder":holder, "sha256":record.sha256,
        "build":record.build, "capability":capability(cache.key(), &record.build)
    });
    // Keep the last successful build available while the next one builds.
    // NamedTempFile is private and persist replaces atomically.
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "cannot stage receipt")?;
    file.write_all(receipt.to_string().as_bytes())
        .map_err(|_| "cannot write receipt")?;
    file.persist(dir.join(RECEIPT))
        .map_err(|_| "cannot publish receipt")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_build_step_checks_the_executable_before_caching() -> std::io::Result<()> {
        use super::super::tests::{jail, runner_repo};
        for protocol in [0, aura_core_protocol::cloud::NODE_PROTOCOL] {
            let top = tempfile::tempdir()?;
            let script = format!(
                r#"printf '#!/bin/sh\n[ "$*" = "node protocol" ] && echo {protocol}\n' > "$AURA_CLOUD_BINARY_OUT"
chmod +x "$AURA_CLOUD_BINARY_OUT"
"#
            );
            let spec = runner_repo(top.path(), true, &script);
            let mut publisher = Publisher::open(spec, jail(top.path()))?;
            publisher.channel.enabled = true;
            let tick = publisher.tick().await;
            assert_eq!(matches!(tick, Tick::Published(_)), protocol != 0);
            assert_eq!(
                publisher.store().attested().builds.is_empty(),
                protocol == 0
            );
        }
        Ok(())
    }

    #[test]
    fn only_exact_green_pushes_and_merged_main_prs_count() {
        let sha = "a".repeat(40);
        let run = json!({"workflow_id":WORKFLOW,"path":".github/workflows/ci.yml",
            "repository":{"id":REPO_ID},"head_repository":{"id":REPO_ID},
            "head_sha":sha,"head_branch":"main","event":"push","status":"completed","conclusion":"success"});
        assert!(green(&run, &sha));
        assert!(!green(&run, &"b".repeat(40)));
        for (field, value) in [
            ("event", json!("pull_request")),
            ("head_repository", json!({"id":42})),
            ("workflow_id", json!(123)),
            ("status", json!("queued")),
            ("conclusion", json!("failure")),
        ] {
            let mut bad = run.clone();
            bad[field] = value;
            assert!(!green(&bad, &sha));
        }
        let mut prs = json!([{"base":{"repo":{"id":REPO_ID},"ref":"main"},
            "merged_at":"2026-12-14","merge_commit_sha":sha}]);
        assert!(merged(&prs, &sha));
        assert!(!merged(&prs, &"b".repeat(40)));
        prs[0]["merged_at"] = Value::Null;
        assert!(!merged(&prs, &sha));
    }

    #[test]
    fn only_intact_attested_tips_replace_the_receipt() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = super::super::CacheStore::open(dir.path())?;
        let binary = dir.path().join("aura");
        std::fs::write(&binary, b"first")?;
        let input = store::Published {
            commit: &"a".repeat(40),
            dir: DIR,
            binary: &binary,
            now_ms: 1,
        };
        let promote = |r: &BuildRecord| promote_record(&cache, r, "holder", dir.path());
        let record = cache.publish(input)?;
        cache.touch(&record.build, 2)?;
        assert!(promote(&record).is_ok());
        let path = dir.path().join(RECEIPT);
        let before = std::fs::read(&path)?;
        let receipt: Value = serde_json::from_slice(&before)?;
        assert_eq!(receipt["sha256"], record.sha256);
        assert_eq!(
            receipt["protocol"],
            aura_core_protocol::cloud::NODE_PROTOCOL
        );
        std::fs::write(&binary, b"next")?;
        for origin in [BuildOrigin::Requested, BuildOrigin::Pushed] {
            let r = cache.publish_as(
                input,
                store::Provenance {
                    origin,
                    ..Default::default()
                },
            )?;
            assert!(promote(&r).is_err());
        }
        let r = cache.publish(input)?;
        std::fs::write(cache.packed_path(&r.build), b"damaged")?;
        assert!(promote(&r).is_err());
        assert!(std::fs::read(&path)? == before);
        Ok(())
    }
}
