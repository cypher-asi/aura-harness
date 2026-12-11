//! Starting a jail's steps, making its user and folders, and reading what
//! a build left.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::{
    passed, Jail, Lane, Launcher, Step, StepKind, BUILD_SCRIPT, FETCH_SCRIPT, HIDDEN, MAX_OUTPUT,
    PROPERTIES, PROVISION_TIMEOUT, PROXIES, STOP_TIMEOUT,
};

/// Makes the build user and the jail's folders; `$1` the user, `$2` the
/// root, `$3` the cache's folder in it, `$4` rustup (or empty).
const PROVISION_SCRIPT: &str = r#"set -eu
user="$1"; root="$2"; ns="$3"; rustup_bin="$4"; node="$(id -un)"
if ! id -u "$user" >/dev/null 2>&1; then
  sudo -n useradd --system --user-group --no-create-home --home-dir "$root" --shell /usr/sbin/nologin "$user"
fi
for group in $(id -nG "$user"); do
  case "$group" in sudo|admin|wheel|docker|root) echo "$user may not be in group $group" >&2; exit 1;; esac
done
sudo -n install -d -o root -g root -m 0755 "$root" "$root/bin" "$ns"
sudo -n install -d -o "$user" -g "$user" -m 0755 "$root/rustup" "$ns/tips" "$ns/requests"
sudo -n install -d -o "$node" -g "$(id -gn)" -m 0755 "$ns/source"
if [ -n "$rustup_bin" ] && ! cmp -s "$rustup_bin" "$root/bin/rustup"; then
  sudo -n install -o root -g root -m 0755 "$rustup_bin" "$root/bin/rustup"
fi
"#;

impl Jail {
    /// The environment a step gets, from nothing: the paths it works in,
    /// its own settings, and the few build variables of `vars` (the
    /// node's) that hold no secret.
    #[must_use]
    pub fn environment_from(
        &self,
        cache: &Path,
        step: &Step<'_>,
        vars: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Vec<(String, String)> {
        let lane = self.lane(cache, step.lane);
        let jobs = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1));
        let mut env = vec![
            (
                "PATH".to_string(),
                format!(
                    "{}:/usr/local/bin:/usr/bin:/bin",
                    self.root.join("bin").display()
                ),
            ),
            ("HOME".to_string(), lane.display().to_string()),
            ("LANG".to_string(), "C.UTF-8".to_string()),
            (
                "CARGO_HOME".to_string(),
                lane.join("cargo").display().to_string(),
            ),
            (
                "RUSTUP_HOME".to_string(),
                self.rustup_home().display().to_string(),
            ),
            ("CARGO_BUILD_JOBS".to_string(), jobs.to_string()),
            ("CARGO_TERM_COLOR".to_string(), "never".to_string()),
        ];
        if step.kind == StepKind::Build {
            env.push(("CARGO_NET_OFFLINE".to_string(), "true".to_string()));
        }
        env.extend(passed(vars));
        env.extend(
            step.settings
                .iter()
                .map(|(name, value)| ((*name).to_string(), value.clone())),
        );
        env
    }

    /// The command that runs `step` for the cache at `cache` as unit
    /// `unit`.
    #[must_use]
    pub fn command(&self, cache: &Path, step: &Step<'_>, unit: &str) -> std::process::Command {
        let env = self.environment_from(cache, step, std::env::vars_os());
        let lane = self.lane(cache, step.lane);
        let script = match step.kind {
            StepKind::Fetch => FETCH_SCRIPT,
            StepKind::Build => BUILD_SCRIPT,
        };
        match self.launcher {
            Launcher::Unconfined => {
                let mut command = std::process::Command::new("bash");
                command
                    .args(["-c", script, "aura-jail"])
                    .current_dir(&lane)
                    .env_clear()
                    .envs(env);
                command
            }
            Launcher::Systemd => self.systemd_command(&lane, step, unit, env, script),
        }
    }

    fn systemd_command(
        &self,
        lane: &Path,
        step: &Step<'_>,
        unit: &str,
        env: Vec<(String, String)>,
        script: &str,
    ) -> std::process::Command {
        let mut command = std::process::Command::new("sudo");
        command.args([
            "-n",
            "systemd-run",
            "--quiet",
            "--wait",
            "--pipe",
            "--collect",
            "--service-type=exec",
            "--nice=19",
        ]);
        command
            .arg(format!("--unit={unit}"))
            .arg(format!("--uid={}", self.user))
            .arg(format!("--gid={}", self.user))
            .arg(format!("--working-directory={}", lane.display()));
        for property in self.properties(lane, step) {
            command.arg("-p").arg(property);
        }
        for (name, value) in env {
            command.arg(format!("--setenv={name}={value}"));
        }
        command.args(["--", "/bin/bash", "-c", script, "aura-jail"]);
        command
    }

    /// The unit settings of `step` in `lane`.
    fn properties(&self, lane: &Path, step: &Step<'_>) -> Vec<String> {
        let mut properties: Vec<String> = PROPERTIES.iter().map(|p| (*p).to_string()).collect();
        let mut writable = format!("ReadWritePaths={}", lane.display());
        if step.kind == StepKind::Fetch {
            writable.push_str(&format!(" {}", self.rustup_home().display()));
        }
        properties.push(writable);
        properties.push(format!("InaccessiblePaths={}", HIDDEN.join(" ")));
        if step.kind == StepKind::Build {
            properties.push("PrivateNetwork=yes".to_string());
        }
        properties.push(format!(
            "RuntimeMaxSec={}",
            step.timeout.as_secs().saturating_add(60)
        ));
        properties
    }

    /// Run `step` for the cache at `cache`, its output appended to its
    /// log.
    ///
    /// # Errors
    /// It couldn't start, failed, or took longer than its limit.
    pub async fn run(&self, cache: &Path, step: &Step<'_>) -> Result<(), String> {
        let unit = format!(
            "aura-build-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        );
        let shown = step.log.display();
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(step.log)
            .map_err(|e| format!("opening {shown}: {e}"))?;
        let err_log = log
            .try_clone()
            .map_err(|e| format!("opening {shown}: {e}"))?;
        let mut command = tokio::process::Command::from(self.command(cache, step, &unit));
        command
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(err_log)
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|e| format!("starting the {:?} step: {e}", step.kind))?;
        match tokio::time::timeout(step.timeout, child.wait()).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            Ok(Ok(status)) => Err(format!("the {:?} step {status}; see {shown}", step.kind)),
            Ok(Err(e)) => Err(format!("waiting for the {:?} step: {e}", step.kind)),
            Err(_) => {
                let _ = child.start_kill();
                self.stop(&unit).await;
                Err(format!(
                    "the {:?} step took longer than {} s",
                    step.kind,
                    step.timeout.as_secs()
                ))
            }
        }
    }

    /// Stop unit `unit` and everything in it.
    async fn stop(&self, unit: &str) {
        if self.launcher != Launcher::Systemd {
            return;
        }
        let stop = tokio::process::Command::new("sudo")
            .args(["-n", "systemctl", "stop", unit])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status();
        if !matches!(tokio::time::timeout(STOP_TIMEOUT, stop).await, Ok(Ok(s)) if s.success()) {
            tracing::warn!(%unit, "could not stop a cloud build past its time");
        }
    }

    /// Make the build user and the folders of the cache at `cache`;
    /// changes nothing that is already right.
    ///
    /// # Errors
    /// Why not: no sudo, or the user is in a group it may not be in.
    pub async fn provision(&self, cache: &Path) -> Result<(), String> {
        let ns = self.ns(cache);
        if self.launcher == Launcher::Unconfined {
            for dir in [
                self.root.join("bin"),
                self.rustup_home(),
                self.source(cache),
                self.lane(cache, Lane::Tips),
                self.lane(cache, Lane::Requests),
            ] {
                tokio::fs::create_dir_all(&dir)
                    .await
                    .map_err(|e| format!("creating {}: {e}", dir.display()))?;
            }
            return Ok(());
        }
        let rustup = which::which("rustup")
            .ok()
            .and_then(|path| std::fs::canonicalize(path).ok())
            .map_or_else(String::new, |path| path.display().to_string());
        let script = format!("{PROVISION_SCRIPT}{}", self.link_proxies());
        let run = tokio::process::Command::new("bash")
            .args(["-c", &script, "aura-provision", &self.user])
            .arg(&self.root)
            .arg(&ns)
            .arg(&rustup)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let output = tokio::time::timeout(PROVISION_TIMEOUT, run)
            .await
            .map_err(|_| "making the build user took too long".to_string())?
            .map_err(|e| format!("making the build user: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "making the build user: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }

    /// The shell that links rustup's proxies in `bin/`.
    fn link_proxies(&self) -> String {
        PROXIES
            .iter()
            .map(|proxy| {
                format!(
                    "[ -L \"$root/bin/{proxy}\" ] || sudo -n ln -sfn rustup \"$root/bin/{proxy}\"\n"
                )
            })
            .collect()
    }

    /// The binary a build in `lane` left for the cache at `cache`.
    /// Blocking.
    ///
    /// # Errors
    /// It left none, its path leads anywhere but the lane's `out/aura`,
    /// it isn't a regular file, or it is larger than [`MAX_OUTPUT`].
    pub fn read_output(&self, cache: &Path, lane: Lane) -> Result<Vec<u8>, String> {
        let dir = self.lane(cache, lane);
        let expected: PathBuf = std::fs::canonicalize(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .join("out")
            .join("aura");
        let out = self.output(cache, lane);
        let real = std::fs::canonicalize(&out)
            .map_err(|e| format!("the build left no {}: {e}", out.display()))?;
        if real != expected {
            return Err(format!(
                "the build's output {} leads elsewhere",
                out.display()
            ));
        }
        let meta =
            std::fs::symlink_metadata(&real).map_err(|e| format!("{}: {e}", out.display()))?;
        if !meta.file_type().is_file() {
            return Err(format!("{} isn't a regular file", out.display()));
        }
        if meta.len() > MAX_OUTPUT {
            return Err(format!("{} is over {MAX_OUTPUT} bytes", out.display()));
        }
        std::fs::read(&real).map_err(|e| format!("{}: {e}", out.display()))
    }
}
