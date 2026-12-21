//! What the fake's guests answer to `Exec`: the node's commands on a
//! machine, a hub's setup and checks, a runner's receipt.

use super::*;
use crate::hub_auth::Jwk;
use ed25519_dalek::SigningKey;

/// `aura node claim -h` as a node build prints it; `model_only` is false
/// for a build from before model-only claims, whose help has no such
/// line.
fn claim_help(model_only: bool) -> String {
    let mut help = String::from(
        "Usage: aura node claim [OPTIONS]\n\nOptions:\n      --stdin       Read the claim from stdin\n",
    );
    if model_only {
        help.push_str("      --model-only  Replace only the current claim's model plans\n");
    }
    help
}

/// What a command that printed `out` and succeeded answers.
fn ok(out: &str) -> ExecOut {
    ExecOut {
        exit_code: 0,
        stdout: out.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

/// What a command that failed without printing anything answers.
const fn failed(exit_code: i32) -> ExecOut {
    ExecOut {
        exit_code,
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

impl FakeState {
    /// The error queued for the next `Exec` of `command`, if any.
    pub(super) fn exec_failure(&mut self, command: &str) -> Option<BoxdError> {
        let at = self
            .exec_failures
            .iter()
            .position(|(suffix, _)| command.ends_with(suffix))?;
        Some(self.exec_failures.remove(at).1)
    }

    /// A model-only update: an old node's CLI rejects the flag as clap
    /// does (status 2, nothing on stdout), a current one acknowledges the
    /// revision it was sent.
    fn model_update(&mut self, command: &str, stdin: Vec<u8>) -> ExecOut {
        let revision = serde_json::from_slice::<serde_json::Value>(&stdin)
            .ok()
            .and_then(|input| input.get("revision").cloned());
        self.stdins.push((command.to_string(), stdin));
        if self.old_node {
            return failed(2);
        }
        if let Some(exit_code) = self.next_model_exit.take() {
            return failed(exit_code);
        }
        let revision = self.next_model_ack.take().map(Into::into).or(revision);
        ExecOut {
            exit_code: i32::from(revision.is_none()),
            stdout: serde_json::json!({"revision": revision})
                .to_string()
                .into_bytes(),
            stderr: vec![],
        }
    }

    fn receipt(&self) -> Option<String> {
        self.stdins
            .iter()
            .rev()
            .find(|(cmd, _)| cmd.contains("cat > /var/lib/aura/runner.receipt"))
            .map(|(_, input)| String::from_utf8_lossy(input).into_owned())
    }

    /// What a hub's machine answers to its setup, checks and key commands;
    /// nothing for any other command.
    fn hub_reply(&mut self, command: &str) -> ExecOut {
        if command.contains("systemd-run") {
            return ok("started\n");
        }
        if command.contains("aura-hub-setup; if") || command.starts_with("d=") {
            if self.setup_polls > 0 {
                self.setup_polls -= 1;
                return ok("running\n");
            }
            return ok(&format!("status={}\ninstalled\n", self.setup_exit));
        }
        if command.ends_with("hub cloud-setup check") {
            return match &self.checks_fail {
                Some(why) => ExecOut {
                    exit_code: 1,
                    stdout: why.as_bytes().to_vec(),
                    stderr: Vec::new(),
                },
                None => ok("ok\n"),
            };
        }
        if command.ends_with(" hub key") {
            if let Some(key) = &self.public_key {
                return ok(&format!(r#"{{"jwk":{key}}}"#));
            }
            let key = SigningKey::from_bytes(&[9; 32]).verifying_key();
            let jwk = serde_json::json!({ "jwk": Jwk::of(&key), "jkt": "x" });
            return ok(&jwk.to_string());
        }
        ok("")
    }
}

impl FakeBoxd {
    pub(super) fn answer(&self, machine: &str, command: &str, stdin: Option<Vec<u8>>) -> ExecOut {
        let mut state = self.state();
        if let Some(stdin) = stdin {
            if command.ends_with("node claim --stdin --model-only") {
                return state.model_update(command, stdin);
            }
            state.stdins.push((command.to_string(), stdin));
        }
        if state.digest_failure && command.contains("sha256sum -c") {
            return failed(1);
        }
        drop(state);
        self.reply(machine, command)
    }

    fn reply(&self, machine: &str, command: &str) -> ExecOut {
        let mut state = self.state();
        if command.ends_with("node claim --stdin") {
            let reply = state.claim_reply.as_deref().unwrap_or_default();
            return ok(&reply.replace("{machine}", state.resolve(machine)));
        }
        if command.ends_with("node claim -h") {
            return ok(&claim_help(!state.old_node));
        }
        if command == "cat /home/boxd/aura-builds/main-v1.json" {
            return ok(state.main_release.as_deref().unwrap_or_default());
        }
        if command.ends_with("/v1/queue/managed") {
            return ok(state.queue_reply.as_deref().unwrap_or_default());
        }
        if command == "cat /var/lib/aura/runner.receipt" {
            return ok(&state.receipt().unwrap_or_default());
        }
        state.hub_reply(command)
    }
}
