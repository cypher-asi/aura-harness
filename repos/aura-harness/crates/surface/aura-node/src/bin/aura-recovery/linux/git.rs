//! No checkout, hooks, helpers, redirects, shared objects or caller-selected
//! transports. Local filesystem transport only exists in the unit test binary.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{collections::BTreeMap, process::Stdio};
use tokio::{
    fs::File,
    io::{copy, AsyncSeekExt},
    process::Command,
};

const PACK_LIMIT: u64 = 2 << 30;
const OUTPUT_LIMIT: u64 = 65536;
pub(super) struct Stage(tempfile::TempDir);
impl Stage {
    pub async fn new() -> Result<Self> {
        let stage = Self(tokio::task::spawn_blocking(tempfile::tempdir).await??);
        stage
            .run(&["init", "--bare", "--template=", "--object-format=sha1"])
            .await?;
        Ok(stage)
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new("/usr/bin/git");
        cmd.current_dir(self.0.path())
            .kill_on_drop(true)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "/nonexistent")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", "")
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "fetch.fsckObjects=true",
                "-c",
                "http.followRedirects=false",
                "-c",
                "gc.auto=0",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped());
        cmd
    }
    async fn run(&self, args: &[&str]) -> Result<String> {
        output(self.command().args(args)).await
    }

    fn transport(&self, grant: &Grant) -> Result<(Command, String)> {
        ensure!(grant.expires_at > now()?);
        let mut cmd = self.command();
        #[cfg(test)]
        if let Some(local) = &grant.local {
            cmd.env("GIT_ALLOW_PROTOCOL", "file");
            return Ok((cmd, local.to_str().context("invalid path")?.into()));
        }
        let url = format!("https://github.com/{}.git", grant.binding.repository);
        let basic = STANDARD.encode(format!("x-access-token:{}", grant.token));
        cmd.env("GIT_ALLOW_PROTOCOL", "https")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.https://github.com/.extraHeader")
            .env(
                "GIT_CONFIG_VALUE_0",
                format!("Authorization: Basic {basic}"),
            );
        Ok((cmd, url))
    }
    async fn refs(&self, grant: &Grant, pattern: &str) -> Result<Vec<Target>> {
        let (mut cmd, url) = self.transport(grant)?;
        let refs = output(cmd.args(["ls-remote", "--refs", &url, pattern])).await?;
        let mut targets = Vec::new();
        for line in refs.lines() {
            let (sha, reference) = line.split_once('\t').context("invalid ref")?;
            ensure!(oid(sha) && reference.starts_with(&grant.binding.prefix()));
            ensure!(targets.len() < 32);
            targets.push(Target {
                sha: sha.into(),
                reference: reference.into(),
            });
        }
        Ok(targets)
    }
    pub async fn tip(&self, grant: &Grant, reference: &str) -> Result<Option<String>> {
        self.run(&["check-ref-format", reference]).await?;
        let mut targets = self.refs(grant, reference).await?;
        ensure!(targets.len() <= 1);
        if let Some(target) = targets.pop() {
            ensure!(target.reference == reference);
            return Ok(Some(target.sha));
        }
        Ok(None)
    }
    pub async fn commit(&self, sha: &str) -> Result<String> {
        ensure!(oid(sha));
        ensure!(self.run(&["cat-file", "-t", sha]).await? == "commit\n");
        self.run(&["cat-file", "commit", sha]).await
    }
    pub async fn load(&self, grant: &Grant, target: &Target) -> Result<u64> {
        let (mut cmd, url) = self.transport(grant)?;
        output(cmd.args([
            "fetch",
            "--no-tags",
            "--no-recurse-submodules",
            &url,
            &target.reference,
        ]))
        .await?;
        ensure!(
            self.run(&["rev-parse", "--verify", "FETCH_HEAD"])
                .await?
                .trim()
                == target.sha
        );
        commit::verify(
            &self.commit(&target.sha).await?,
            &target.reference,
            &grant.binding.members[0],
        )
    }
    pub async fn check_selection(&self, grant: &Grant, reference: &str, time: u64) -> Result<()> {
        let refs = self
            .refs(grant, &format!("{}*", grant.binding.prefix()))
            .await?;
        ensure!(refs.len() < 32 || refs.iter().any(|target| target.reference == reference));
        let mut seen = std::collections::BTreeSet::new();
        for target in refs {
            let stamp = self.load(grant, &target).await?;
            ensure!(stamp < time && seen.insert(stamp));
        }
        Ok(())
    }
    pub async fn newest(&self, grant: &Grant) -> Result<Option<Target>> {
        let pattern = format!("{}*", grant.binding.prefix());
        let mut verified = BTreeMap::new();
        for target in self.refs(grant, &pattern).await? {
            let time = self.load(grant, &target).await?;
            ensure!(verified.insert(time, target).is_none());
        }
        Ok(verified.pop_last().map(|(_, target)| target))
    }
    pub async fn publish(
        &self,
        grant: &Grant,
        reference: &str,
        sha: &str,
        previous: Option<&str>,
    ) -> Result<()> {
        let (mut cmd, url) = self.transport(grant)?;
        let guard = format!(
            "--force-with-lease={reference}:{}",
            previous.unwrap_or_default()
        );
        let refspec = format!("{sha}:{reference}");
        let result = output(cmd.args([
            "push",
            "--porcelain",
            "--no-follow-tags",
            &guard,
            &url,
            &refspec,
        ]))
        .await?;
        // Even an already up-to-date destination is not evidence of our CAS.
        ensure!(result.lines().any(|line| line.starts_with(&format!(
            "{}\t{refspec}\t",
            if previous.is_some() { ' ' } else { '*' }
        ))));
        Ok(())
    }
    pub async fn send(&self, socket: &mut UnixStream, sha: &str) -> Result<()> {
        let mut file = scratch().await?;
        let mut child = self
            .command()
            .args(["pack-objects", "--stdout", "--revs"])
            .stdin(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .context("stdin")?
            .write_all(format!("{sha}\n").as_bytes())
            .await?;
        let size = copy(
            &mut child.stdout.take().context("stdout")?.take(PACK_LIMIT + 1),
            &mut file,
        )
        .await?;
        ensure!((1..=PACK_LIMIT).contains(&size) && child.wait().await?.success());
        file.rewind().await?;
        socket.write_u64(size).await?;
        ensure!(copy(&mut file, socket).await? == size);
        Ok(())
    }
    pub async fn receive(&self, socket: &mut UnixStream) -> Result<String> {
        let mut sha = [0; 40];
        socket.read_exact(&mut sha).await?;
        let sha = std::str::from_utf8(&sha)?;
        ensure!(oid(sha));
        let size = socket.read_u64().await?;
        ensure!((1..=PACK_LIMIT).contains(&size));
        let mut file = scratch().await?;
        ensure!(copy(&mut socket.take(size), &mut file).await? == size);
        file.rewind().await?;
        output(
            self.command()
                .args(["index-pack", "--stdin", "--strict"])
                .stdin(file.into_std().await),
        )
        .await?;
        self.run(&["fsck", "--strict", "--no-dangling", sha])
            .await?;
        Ok(sha.into())
    }
}
async fn scratch() -> Result<File> {
    Ok(File::from_std(
        tokio::task::spawn_blocking(tempfile::tempfile).await??,
    ))
}
async fn output(cmd: &mut Command) -> Result<String> {
    let mut child = cmd.spawn()?;
    let mut bytes = Vec::new();
    let count = child
        .stdout
        .take()
        .context("stdout")?
        .take(OUTPUT_LIMIT + 1)
        .read_to_end(&mut bytes)
        .await?;
    ensure!(
        count as u64 <= OUTPUT_LIMIT && child.wait().await?.success(),
        "Git operation refused"
    );
    Ok(String::from_utf8(bytes)?)
}

#[cfg(test)]
mod tests;
