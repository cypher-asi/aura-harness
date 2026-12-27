//! Status metadata is advisory only. Never log guest streams or command data.
use super::{json, process_id, validate_reply, Duration, Error, Reason, Selection, Value};

// Check the option without reading stdin or retrying a mutating request.
const CALL: &str = "fail=-f; if curl -q --fail-with-body --version >/dev/null 2>&1; then \
    fail=--fail-with-body; fi; curl -q \"$fail\" -sS --noproxy '*' --max-time 40 --max-filesize 4194304 \
    --write-out '%{stderr}\\naura-http:%{http_code}\\n' \
    -H @/var/lib/aura/runner.header -H 'Content-Type: application/json' --data-binary @- \
    http://127.0.0.1:8080/v1/queue/managed";

pub(super) fn http_status(stderr: &[u8]) -> Option<u16> {
    let line = stderr.strip_suffix(b"\n")?.rsplit(|&b| b == b'\n').next()?;
    let digits = line.strip_prefix(b"aura-http:")?;
    if digits.len() != 3 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let status = std::str::from_utf8(digits).ok()?.parse().ok()?;
    (100..600).contains(&status).then_some(status)
}

fn operation(action: &str) -> &'static str {
    [
        "prepare",
        "probe",
        "stage",
        "refresh",
        "page",
        "entries",
        "act",
        "log",
        "drain",
        "release-if-drained",
    ]
    .into_iter()
    .find(|&known| known == action)
    .unwrap_or("unknown")
}

// Existing nodes return plain text. Never normalize, log or reflect guest bytes.
fn rejection_code(exit: i32, status: Option<u16>, body: &[u8]) -> &'static str {
    if exit != 22 || status != Some(409) {
        return "unknown";
    }
    match body {
        b"managed runner process changed" => "process_changed",
        b"runner already staged" => "already_staged",
        b"no staged runner" => "not_staged",
        b"runner does not hold the requested live lease" => "runner_lease_not_held",
        b"runner not drained or lease release failed" => "not_drained_or_release_failed",
        b"journal has a running entry" => "journal_running",
        b"pending entries must be pushed to origin" => "pending_not_pushed",
        b"runner requires a fresh clone" => "fresh_clone_required",
        b"hub no longer holds the requested live lease" => "hub_lease_not_held",
        b"wrong managed clone or target" => "wrong_clone_or_target",
        b"wrong managed repository" => "wrong_repository",
        _ => "unknown",
    }
}

// Guest metadata can explain a refusal, never authorize a result. Unknown
// bodies stay opaque even if they contain a recognizable substring.
fn exit_reason(exit: i32, status: Option<u16>, code: &str) -> Reason {
    match (exit, status, code) {
        (22, Some(401 | 403), _) => Reason::NodeAccess,
        (22, Some(409), "process_changed") => Reason::Receipt,
        (22, Some(409), "hub_lease_not_held" | "runner_lease_not_held") => Reason::Lease,
        (22, Some(409), "already_staged" | "fresh_clone_required") => Reason::StageOccupied,
        (22, Some(409), "journal_running" | "pending_not_pushed") => Reason::StageJournal,
        (22, Some(409), "wrong_repository" | "wrong_clone_or_target") => Reason::StageDestination,
        (22, Some(409), _) => Reason::NodeConflict,
        (22, Some(413), _) | (63, _, _) => Reason::NodeLimit,
        (22, Some(500..=599), _) => Reason::NodeFailure,
        (7 | 28 | 52 | 56, _, _) => Reason::NodeTransport,
        _ => Reason::Dispatch,
    }
}

impl Selection<'_> {
    // A pinned prepare also sends action=probe, so use the actual pin, not the action.
    pub(super) async fn dispatch(
        &self,
        id: &str,
        command: Value,
        pin: Option<&str>,
    ) -> Result<Value, Error> {
        let stdin = Some(command.to_string().into_bytes());
        let out = self
            .hubs
            .boxd
            .exec(id, CALL, stdin, Duration::from_secs(42))
            .await;
        let metadata = out.as_ref().ok();
        let refuse = |failure: &'static str, reason: Reason| {
            let status = metadata.and_then(|o| http_status(&o.stderr));
            let code = metadata.map_or("unknown", |o| {
                rejection_code(o.exit_code, status, &o.stdout)
            });
            tracing::warn!(parent: None, runner_trace = self.runner_trace,
                phase = if pin.is_some() { "pinned" } else { "initial_probe" },
                failure, vm_exit = metadata.map(|o| o.exit_code),
                http_status = status, operation = operation(&self.request.action), rejection_code = code,
                "managed runner dispatch failed");
            Error::Managed(match (failure, metadata) {
                ("exit", Some(out)) => exit_reason(out.exit_code, status, code),
                _ => reason,
            })
        };
        let out = metadata.ok_or_else(|| refuse("transport", Reason::NodeTransport))?;
        if !out.success() {
            return Err(refuse("exit", Reason::Dispatch));
        }
        if out.stdout.len() > 4 * 1024 * 1024 {
            return Err(refuse("size", Reason::NodeLimit));
        }
        let reply = self
            .decode(id, &out.stdout)
            .map_err(|category| refuse(category, Reason::Dispatch))?;
        if let Some(process) = pin {
            if reply["process_id"] != process {
                return Err(refuse("process_pin", Reason::Receipt));
            }
            validate_reply(&self.request, &self.slot.name, &reply, (self.hubs.clock)()).map_err(
                |error| match error {
                    Error::Managed(Reason::Dispatch) => refuse("result", Reason::Dispatch),
                    _ => refuse("lease", Reason::Lease),
                },
            )?;
        } else if !reply["lease"].is_null() {
            return Err(refuse("lease", Reason::Lease));
        } else if !reply["result"].is_null() {
            return Err(refuse("result", Reason::Dispatch));
        }
        Ok(reply)
    }

    fn decode(&self, id: &str, raw: &[u8]) -> Result<Value, &'static str> {
        let answer: Value = serde_json::from_slice(raw).map_err(|_| "json")?;
        if answer["name"] != self.slot.name || answer["instance_id"] != id {
            return Err("instance");
        }
        if answer["repository"] != self.request.repository
            || answer["repository_id"] != self.request.repository_id
        {
            return Err("repository");
        }
        if answer["target"] != self.request.target {
            return Err("target");
        }
        if answer["build"] != self.release.build {
            return Err("build");
        }
        if !answer["process_id"].as_str().is_some_and(process_id) {
            return Err("process_id");
        }
        if answer.get("lease").is_none() {
            return Err("missing_lease");
        }
        if answer.get("result").is_none() {
            return Err("missing_result");
        }
        // Do not reflect unknown node fields to a device.
        Ok(
            json!({"name":answer["name"],"instance_id":id,"repository":answer["repository"],
            "repository_id":answer["repository_id"],"target":answer["target"],"build":answer["build"],
            "process_id":answer["process_id"],"lease":answer["lease"],"result":answer["result"]}),
        )
    }
}
