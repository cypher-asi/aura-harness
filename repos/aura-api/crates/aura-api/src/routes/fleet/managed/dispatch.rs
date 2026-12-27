//! Status metadata is advisory only. Never log guest streams or command data.
use super::{json, process_id, validate_reply, Duration, Error, Reason, Selection, Value};

const CALL: &str = "curl -q -fsS --noproxy '*' --max-time 40 --max-filesize 4194304 \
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

impl Selection<'_> {
    // A pinned prepare also sends action=probe, so use the actual pin, not the action.
    pub(super) async fn dispatch(
        &self,
        id: &str,
        command: Value,
        pin: Option<&str>,
    ) -> Result<Value, Error> {
        let out = self
            .hubs
            .boxd
            .exec(
                id,
                CALL,
                Some(command.to_string().into_bytes()),
                Duration::from_secs(42),
            )
            .await;
        let metadata = out.as_ref().ok();
        let refuse = |failure: &'static str, reason: Reason| {
            tracing::warn!(parent: None, runner_trace = self.runner_trace,
                phase = if pin.is_some() { "pinned" } else { "initial_probe" },
                failure, vm_exit = metadata.map(|o| o.exit_code),
                http_status = metadata.and_then(|o| http_status(&o.stderr)),
                "managed runner dispatch failed");
            Error::Managed(reason)
        };
        let out = metadata.ok_or_else(|| refuse("transport", Reason::Dispatch))?;
        if !out.success() {
            return Err(refuse("exit", Reason::Dispatch));
        }
        if out.stdout.len() > 4 * 1024 * 1024 {
            return Err(refuse("size", Reason::Dispatch));
        }
        let reply = self
            .decode(id, &out.stdout)
            .map_err(|category| refuse(category, Reason::Dispatch))?;
        if let Some(process) = pin {
            if reply["process_id"] != process {
                return Err(refuse("process_pin", Reason::Dispatch));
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
