//! `aura cloud queue-bench`: time the merge queue's check on a fresh boxd
//! machine of each size the org may use, and write the report to
//! `AURA_HOME/queue-bench.md`.

use anyhow::Context;
use aura_app::cloud::queue_runner::bench::{bench_on_boxd, BenchRequest};
use aura_config::MachineSize;

/// The report's file name in `AURA_HOME`.
pub(crate) const REPORT_FILE: &str = "queue-bench.md";

/// Run the benchmark for `repo` (else `origin` of this folder) at `sizes`
/// (else every allowed size).
///
/// # Errors
/// No boxd key, no repository, boxd unreachable, or the report can't be
/// written.
pub(crate) async fn queue_bench(
    sizes: Vec<MachineSize>,
    repo: Option<String>,
) -> anyhow::Result<()> {
    let (config, _) = super::resolved_config().await?;
    let repo = match repo {
        Some(repo) => repo,
        None => origin_url().context("no --repo, and this folder has no `origin` remote")?,
    };
    let home = super::aura_home()?;
    let request = BenchRequest {
        repo,
        sizes,
        install: install_id(&home),
    };
    println!(
        "Benchmarking the merge queue's check for {}: one fresh machine per size, \
         each destroyed when done. This takes a while and is billed by boxd.",
        request.repo
    );
    let report = bench_on_boxd(&config, &request)
        .await
        .context("running the benchmark")?;
    let text = report.markdown();
    let path = home.join(REPORT_FILE);
    std::fs::write(&path, &text).with_context(|| format!("writing {}", path.display()))?;
    println!("{text}\nWritten to {}", path.display());
    Ok(())
}

/// `origin`'s URL in the repository this folder is in, read from its git
/// config (no git process: the invariant keeps those to the executor).
fn origin_url() -> Option<String> {
    let mut dir = std::env::current_dir().ok()?;
    let dot_git = loop {
        let candidate = dir.join(".git");
        if candidate.exists() {
            break candidate;
        }
        dir = dir.parent()?.to_path_buf();
    };
    let git_dir = if dot_git.is_file() {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let linked = dir.join(text.trim().strip_prefix("gitdir:")?.trim());
        match std::fs::read_to_string(linked.join("commondir")) {
            Ok(common) => linked.join(common.trim()),
            Err(_) => linked,
        }
    } else {
        dot_git
    };
    origin_in(&std::fs::read_to_string(git_dir.join("config")).ok()?)
}

/// The `url` of `[remote "origin"]` in a git config's `text`.
fn origin_in(text: &str) -> Option<String> {
    let mut in_origin = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line == "[remote \"origin\"]";
        } else if in_origin {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "url" {
                    return Some(value.trim().to_string());
                }
            }
        }
    }
    None
}

/// This install's id from the hub's placements file, so the machines carry
/// the install's label; `bench` when the hub never placed an agent.
fn install_id(home: &std::path::Path) -> String {
    let placements = home.join("cloud").join("placements.json");
    std::fs::read_to_string(placements)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|file| file.get("install")?.as_str().map(str::to_string))
        .filter(|install| !install.is_empty())
        .unwrap_or_else(|| "bench".to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn origin_is_read_from_the_git_config() {
        let config = "[core]\n\tbare = false\n[remote \"upstream\"]\n\turl = https://x/y\n\
                      [remote \"origin\"]\n\turl = https://github.com/o/r.git\n\tfetch = +refs/*\n";
        assert_eq!(
            origin_in(config).as_deref(),
            Some("https://github.com/o/r.git")
        );
        assert_eq!(origin_in("[core]\n"), None);
    }

    #[test]
    fn the_install_id_comes_from_the_placements_file() {
        let home = std::env::temp_dir().join(format!("aura-qbench-{}", std::process::id()));
        std::fs::create_dir_all(home.join("cloud")).unwrap();
        assert_eq!(install_id(&home), "bench");
        std::fs::write(
            home.join("cloud/placements.json"),
            r#"{"install":"ab12cd"}"#,
        )
        .unwrap();
        assert_eq!(install_id(&home), "ab12cd");
        std::fs::remove_dir_all(&home).unwrap();
    }
}
