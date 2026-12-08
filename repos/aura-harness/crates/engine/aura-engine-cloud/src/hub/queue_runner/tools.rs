//! The tools a merge queue runner's checks look for beyond the base
//! snapshot's. `.aura/queue-check.sh` runs the tests with cargo-nextest
//! when `cargo nextest` answers (in parallel across test binaries, each
//! test with `.config/nextest.toml`'s time limit), else with `cargo test`,
//! one test binary at a time. The base snapshot has no nextest, and a
//! runner's machine outlives snapshots, so the hub installs it each time
//! it makes or wakes the runner's machine: once, then a quick no-op.

use std::time::Duration;

use super::CloudHub;

/// Longest the install may take: one download of a few MiB.
const TOOLS_TIMEOUT: Duration = Duration::from_secs(2 * 60);

/// What [`TOOLS_SCRIPT`] prints when it installed nextest.
const INSTALLED: &str = "nextest installed";

/// Installs cargo-nextest's latest 0.9 release into cargo's own `bin`,
/// where `cargo nextest` finds it, unless one is there; linked into
/// `/usr/local/bin` as the base snapshot links cargo.
const TOOLS_SCRIPT: &str = "set -e; bin=\"${CARGO_HOME:-$HOME/.cargo}/bin\"; \
if [ ! -x \"$bin/cargo-nextest\" ]; then \
case \"$(uname -m)\" in aarch64|arm64) p=linux-arm ;; *) p=linux ;; esac; \
mkdir -p \"$bin\"; curl -fsSL \"https://get.nexte.st/0.9/$p\" | tar zxf - -C \"$bin\"; \
echo 'nextest installed'; fi; \
sudo ln -sf \"$bin/cargo-nextest\" /usr/local/bin/cargo-nextest; \
\"$bin/cargo-nextest\" nextest --version | head -n 1";

impl CloudHub {
    /// Install the tools the runner `machine`'s checks look for
    /// ([`TOOLS_SCRIPT`]). Best effort: without them the checks run as
    /// before, so a failure is logged and the start goes on.
    pub(super) async fn ensure_runner_tools(&self, machine: &str) {
        let out = self
            .fleet
            .provider()
            .exec(machine, TOOLS_SCRIPT, None, TOOLS_TIMEOUT)
            .await;
        match out {
            Ok(out) if out.success() => {
                let said = out.stdout_text();
                if said.contains(INSTALLED) {
                    let version = said.lines().last().unwrap_or_default().trim().to_string();
                    tracing::info!(%machine, %version, "Installed cargo-nextest on the merge queue runner");
                }
            }
            Ok(out) => {
                tracing::warn!(%machine, stderr = %out.stderr_summary(300), "Could not install cargo-nextest on the merge queue runner; its tests run with cargo test");
            }
            Err(error) => {
                tracing::warn!(%machine, %error, "Could not install cargo-nextest on the merge queue runner; its tests run with cargo test");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`TOOLS_SCRIPT`] in `home`, with `sudo` and `uname` stubbed and
    /// nothing reachable; its output, or `None` when it failed.
    fn run_in(home: &std::path::Path) -> Option<String> {
        let stubs = home.join("stubs");
        std::fs::create_dir_all(&stubs).ok()?;
        for (name, body) in [("sudo", "exit 0"), ("curl", "exit 7")] {
            let path = stubs.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).ok()?;
            make_executable(&path);
        }
        let path = format!(
            "{}:{}",
            stubs.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = std::process::Command::new("sh")
            .args(["-c", TOOLS_SCRIPT])
            .env("HOME", home)
            .env_remove("CARGO_HOME")
            .env("PATH", path)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn make_executable(path: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
    }

    #[test]
    fn a_runner_with_nextest_downloads_nothing() {
        let home = tempfile::tempdir().expect("temp dir");
        let bin = home.path().join(".cargo/bin");
        std::fs::create_dir_all(&bin).expect("cargo bin");
        let nextest = bin.join("cargo-nextest");
        std::fs::write(&nextest, "#!/bin/sh\necho 'cargo-nextest 0.9.99'\n").expect("stub");
        make_executable(&nextest);
        let said = run_in(home.path()).expect("the script passes without a download");
        assert_eq!(said.trim(), "cargo-nextest 0.9.99");
    }

    #[test]
    fn a_failed_download_fails_the_script() {
        let home = tempfile::tempdir().expect("temp dir");
        assert_eq!(run_in(home.path()), None);
    }
}
