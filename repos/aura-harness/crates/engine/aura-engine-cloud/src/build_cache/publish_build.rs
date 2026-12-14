//! One build, from its source to its binary: the node prepares the
//! commit in its source clone, then the jail fetches and builds it
//! (`jail.rs`), and the node takes the binary into its staging folder.

use std::path::{Path, PathBuf};

use super::super::delta_apply;
use super::super::jail::{Lane, Step, StepKind, FETCH_TIMEOUT};
use super::super::key::is_safe_dir;
use super::super::toolchain::{self, Toolchain};
use super::{git, git_with, Publisher, SCRIPT};

/// The ref the build fetches from the node's source clone.
const BUILD_REF: &str = "refs/aura/build";
/// The fixed author and date of a commit made from a delta, so the same
/// delta on the same commit is the same commit.
const DELTA_COMMIT_ENV: [(&str, &str); 2] = [
    ("GIT_AUTHOR_DATE", "@0 +0000"),
    ("GIT_COMMITTER_DATE", "@0 +0000"),
];

/// What to build.
pub(super) struct Source<'a> {
    /// The commit
    pub commit: &'a str,
    /// What to fetch from the runner's clone or mirror into the source
    /// clone so it holds `commit`
    pub refspec: String,
    /// A bundle holding commits origin lacks
    pub bundle: Option<&'a Path>,
    /// The source delta to apply on top, its bytes
    pub delta: Option<Vec<u8>>,
    /// The folder, relative to the repo's top, it is built in
    pub dir: &'a str,
    /// Which warm cache it uses
    pub lane: Lane,
}

/// A finished build.
pub(super) struct Built {
    /// The binary, in the cache's staging folder
    pub binary: PathBuf,
    /// Its toolchain's fingerprint
    pub toolchain: Option<String>,
}

impl Publisher {
    /// Prepare, fetch and build `source`; the binary in the cache's
    /// staging folder.
    pub(super) async fn build(&self, source: Source<'_>) -> Result<Built, String> {
        if !is_safe_dir(source.dir) {
            return Err(format!("{:?} isn't a folder of the repo", source.dir));
        }
        let cache = self.store.dir().to_path_buf();
        self.jail.provision(&cache).await?;
        let src = self.jail.source(&cache);
        let commit = self.prepare(&src, &source).await?;
        if !src.join(source.dir).join(SCRIPT).is_file() {
            return Err(format!("{} has no {SCRIPT}", source.dir));
        }
        let (root, dir) = (src.clone(), source.dir.to_string());
        let toolchain = tokio::task::spawn_blocking(move || toolchain::find(&root, &dir))
            .await
            .map_err(|e| e.to_string())??;
        let log = self.store.dir().join("build.log");
        std::fs::File::create(&log).map_err(|e| format!("creating {}: {e}", log.display()))?;
        let fetch = fetch_step(&src, &source, toolchain.as_ref(), &log);
        self.jail.run(&cache, &fetch).await?;
        let mut build = Step {
            kind: StepKind::Build,
            lane: source.lane,
            settings: build_settings(
                &self.jail.output(&cache, source.lane),
                &src,
                &commit,
                &source,
            ),
            timeout: self.timeout,
            log: &log,
        };
        if self.channel.enabled && source.lane == Lane::Tips {
            build.settings.push((
                "AURA_EXPECT_NODE_PROTOCOL",
                aura_core_protocol::cloud::NODE_PROTOCOL.to_string(),
            ));
        }
        self.jail.run(&cache, &build).await?;
        let binary = self.take_output(source.lane).await?;
        Ok(Built {
            binary,
            toolchain: toolchain.map(|t| t.fingerprint),
        })
    }

    /// The node's source clone at `source`'s commit, with its delta
    /// committed on top, at [`BUILD_REF`]; the commit to build.
    async fn prepare(&self, src: &Path, source: &Source<'_>) -> Result<String, String> {
        let origin = self.spec.repo.display().to_string();
        if !src.join(".git").exists() {
            git(src, &["init", "-q"]).await?;
        }
        git(src, &["fetch", "--no-tags", &origin, &source.refspec]).await?;
        if let Some(bundle) = source.bundle {
            git(src, &["fetch", "--no-tags", &bundle.display().to_string()]).await?;
        }
        git(src, &["checkout", "-q", "-f", "--detach", source.commit]).await?;
        git(src, &["clean", "-ffdxq"]).await?;
        let commit = match &source.delta {
            Some(bytes) => commit_delta(src, bytes.clone()).await?,
            None => source.commit.to_string(),
        };
        git(src, &["update-ref", BUILD_REF, &commit]).await?;
        Ok(commit)
    }

    /// Copy the binary the build left in `lane` into the cache's staging
    /// folder, checked (`Jail::read_output`).
    async fn take_output(&self, lane: Lane) -> Result<PathBuf, String> {
        let jail = self.jail.clone();
        let cache = self.store.dir().to_path_buf();
        let staging = cache.join("staging");
        tokio::task::spawn_blocking(move || {
            let bytes = jail.read_output(&cache, lane)?;
            std::fs::create_dir_all(&staging)
                .map_err(|e| format!("creating {}: {e}", staging.display()))?;
            let out = staging.join("aura");
            std::fs::write(&out, bytes).map_err(|e| format!("writing {}: {e}", out.display()))?;
            Ok(out)
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

/// Apply the delta `bytes` in the checkout at `src` and commit it; the
/// commit.
async fn commit_delta(src: &Path, bytes: Vec<u8>) -> Result<String, String> {
    let root = src.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let changes = delta_apply::read(&bytes)?;
        delta_apply::apply(&root, &changes)
    })
    .await
    .map_err(|e| e.to_string())??;
    git(src, &["add", "-A", "-f"]).await?;
    git_with(
        src,
        &[
            "-c",
            "user.name=aura",
            "-c",
            "user.email=aura@localhost",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--no-verify",
            "--allow-empty",
            "-m",
            "aura: the hub's source delta",
        ],
        &DELTA_COMMIT_ENV,
    )
    .await?;
    git(src, &["rev-parse", "HEAD"]).await
}

/// The fetch step of `source`, whose checkout is at `src`.
fn fetch_step<'a>(
    src: &Path,
    source: &Source<'_>,
    toolchain: Option<&Toolchain>,
    log: &'a Path,
) -> Step<'a> {
    let manifest = src.join(source.dir).join("Cargo.toml");
    let mut settings = vec![("AURA_MANIFEST", manifest.display().to_string())];
    if let Some(toolchain) = toolchain {
        settings.push(("AURA_TOOLCHAIN", toolchain.channel.clone()));
        settings.push(("AURA_COMPONENTS", toolchain.components.join(" ")));
    }
    Step {
        kind: StepKind::Fetch,
        lane: source.lane,
        settings,
        timeout: FETCH_TIMEOUT,
        log,
    }
}

/// The build step's settings: where its output goes, the source clone
/// and the commit it builds, the folder and the script.
fn build_settings(
    out: &Path,
    src: &Path,
    commit: &str,
    source: &Source<'_>,
) -> Vec<(&'static str, String)> {
    vec![
        ("AURA_CLOUD_BINARY_OUT", out.display().to_string()),
        (
            "AURA_GIT_SHA",
            source.commit.get(..12).unwrap_or(source.commit).to_string(),
        ),
        ("AURA_SOURCE", src.display().to_string()),
        ("AURA_COMMIT", commit.to_string()),
        ("AURA_DIR", source.dir.to_string()),
        ("AURA_SCRIPT", SCRIPT.to_string()),
    ]
}
