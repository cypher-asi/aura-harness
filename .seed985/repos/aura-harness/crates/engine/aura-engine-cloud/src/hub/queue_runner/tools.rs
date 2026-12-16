//! The tools a merge queue runner's checks look for beyond the base
//! snapshot's. `.aura/queue-check.sh` runs the tests with cargo-nextest
//! when `cargo nextest` answers (in parallel across test binaries, each
//! test with `.config/nextest.toml`'s time limit), else with `cargo test`,
//! one test binary at a time. Its dependency policy, on a manifest change,
//! needs cargo-machete, cargo-deny and cargo-hakari; it installs one it
//! lacks itself the same way, and skips the policy with a warning when it
//! can't. The base snapshot has none of these, and a runner's machine
//! outlives snapshots, so the hub installs them each time it makes or
//! wakes the runner's machine: once, then a quick no-op.

use std::time::Duration;

use super::CloudHub;

/// Longest the install may take: a few downloads of a few MiB each.
const TOOLS_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// What [`TOOLS_SCRIPT`] prints before the tools it installed.
const INSTALLED: &str = "installed:";

/// Installs into cargo's own `bin`, where `cargo <tool>` finds them, the
/// tools that aren't there: cargo-nextest's latest 0.9 release, and
/// cargo-machete, cargo-deny and cargo-hakari's prebuilt releases through
/// cargo-binstall. Each is linked into `/usr/local/bin` as the base
/// snapshot links cargo. Prints `installed:` and the names when it
/// installed any, then nextest's version.
const TOOLS_SCRIPT: &str = "set -e; bin=\"${CARGO_HOME:-$HOME/.cargo}/bin\"; mkdir -p \"$bin\"; \
done=''; \
if [ ! -x \"$bin/cargo-nextest\" ]; then \
case \"$(uname -m)\" in aarch64|arm64) p=linux-arm ;; *) p=linux ;; esac; \
curl -fsSL \"https://get.nexte.st/0.9/$p\" | tar zxf - -C \"$bin\"; done=' cargo-nextest'; fi; \
need=''; for t in machete deny hakari; do [ -x \"$bin/cargo-$t\" ] || need=\"$need cargo-$t\"; done; \
if [ -n \"$need\" ]; then \
if [ ! -x \"$bin/cargo-binstall\" ]; then \
curl -fsSL \"https://github.com/cargo-bins/cargo-binstall/releases/latest/download/cargo-binstall-$(uname -m)-unknown-linux-musl.tgz\" | tar zxf - -C \"$bin\"; fi; \
\"$bin/cargo-binstall\" --no-confirm --locked --disable-telemetry --install-path \"$bin\" $need; done=\"$done$need\"; fi; \
for t in nextest machete deny hakari; do sudo ln -sf \"$bin/cargo-$t\" \"/usr/local/bin/cargo-$t\"; done; \
[ -z \"$done\" ] || echo \"installed:$done\"; \
\"$bin/cargo-nextest\" nextest --version | head -n 1";

impl CloudHub {
    /// Install the tools the runner `machine`'s checks look for
    /// ([`TOOLS_SCRIPT`]). Best effort: without nextest the tests run
    /// with `cargo test`, and a missing policy tool is installed by
    /// `.aura/queue-check.sh` itself, so a failure is logged
    /// and the start goes on.
    pub(super) async fn ensure_runner_tools(&self, machine: &str) {
        let out = self
            .fleet
            .provider()
            .exec(machine, TOOLS_SCRIPT, None, TOOLS_TIMEOUT)
            .await;
        match out {
            Ok(out) if out.success() => {
                let said = out.stdout_text();
                if let Some(tools) = installed(&said) {
                    let nextest = said.lines().last().unwrap_or_default().trim().to_string();
                    tracing::info!(%machine, %tools, %nextest, "Installed the merge queue runner's check tools");
                }
            }
            Ok(out) => {
                tracing::warn!(%machine, stderr = %out.stderr_summary(300), "Could not install the merge queue runner's check tools; without nextest its tests run with cargo test, and queue-check.sh installs cargo-machete, cargo-deny and cargo-hakari itself when a manifest changes");
            }
            Err(error) => {
                tracing::warn!(%machine, %error, "Could not install the merge queue runner's check tools; without nextest its tests run with cargo test, and queue-check.sh installs cargo-machete, cargo-deny and cargo-hakari itself when a manifest changes");
            }
        }
    }
}

/// The tools [`TOOLS_SCRIPT`]'s output `said` it installed, if any.
fn installed(said: &str) -> Option<&str> {
    said.lines()
        .find_map(|line| line.strip_prefix(INSTALLED))
        .map(str::trim)
}

#[cfg(test)]
mod tests;
