//! Calls to a node over boxd's exec API instead of its HTTPS domain.
//!
//! When boxd's proxy can't reach a node (it answers 502 for it, on every
//! call), the node itself may still be running: the machine's shell is
//! reached through boxd's own exec API, which doesn't go through that
//! proxy. A [`NodeClient`] made with [`NodeClient::over_exec`] sends each
//! of its JSON calls as a `curl` to the node on the machine's loopback
//! (`127.0.0.1:NODE_PORT`), so a recall can still seal the agent and copy
//! its record, session, traces and changes home.
//!
//! # Invariants
//!
//! - The node token never appears in a command line: it goes on the
//!   command's stdin, first line, and the body (if any) after it.
//! - Only paths and queries the client builds itself are sent; one with a
//!   quote in it is refused rather than quoted.

use std::sync::Arc;
use std::time::Duration;

use super::{failure_text, NodeClient};
use crate::machine_env::NODE_PORT;
use crate::{CloudResult, VmProvider};
use reqwest::StatusCode;
use serde::de::DeserializeOwned;

/// Longest one call over exec runs, when the request named no timeout.
const EXEC_CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// Where a [`NodeClient`] sends its calls instead of its domain.
#[derive(Clone)]
pub(crate) struct ExecRoute {
    provider: Arc<dyn VmProvider>,
    machine: String,
}

/// A call made ready to go over exec.
struct ExecCall {
    script: String,
    stdin: Vec<u8>,
    timeout: Duration,
}

/// The shell script that sends `method` to `path_and_query` on the node,
/// its token read from the first line of stdin and its body, if
/// `with_body`, from the rest. Prints the body, a newline and the status.
pub(crate) fn loopback_script(
    method: &str,
    path_and_query: &str,
    with_body: bool,
    timeout: Duration,
) -> Option<String> {
    let safe = |s: &str| !s.contains(['\'', '\n', '\\']);
    if !safe(path_and_query) || !method.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let body = if with_body {
        " -H 'Content-Type: application/json' --data-binary @-"
    } else {
        ""
    };
    let secs = timeout.as_secs().max(1);
    Some(format!(
        "IFS= read -r t; exec curl -sS --max-time {secs} -X {method} \
         -H \"Authorization: Bearer $t\"{body} -w '\\n%{{http_code}}' \
         'http://127.0.0.1:{NODE_PORT}{path_and_query}'"
    ))
}

/// What a loopback call printed: its body and status.
fn parse_answer(stdout: &str) -> Option<(StatusCode, &str)> {
    let (body, status) = stdout.rsplit_once('\n')?;
    let status = StatusCode::from_u16(status.trim().parse().ok()?).ok()?;
    Some((status, body))
}

impl NodeClient {
    /// This client, sending its calls over boxd's exec API on `machine`
    /// to the node's loopback port instead of through its domain.
    #[must_use]
    pub fn over_exec(mut self, provider: Arc<dyn VmProvider>, machine: impl Into<String>) -> Self {
        if self.incumbent_only {
            return self;
        }
        self.exec = Some(ExecRoute {
            provider,
            machine: machine.into(),
        });
        self
    }

    /// Whether calls go over exec.
    #[must_use]
    pub const fn is_over_exec(&self) -> bool {
        self.exec.is_some()
    }

    /// Whether the node answers `/health` on its machine's loopback.
    pub(super) async fn healthy_over_exec(&self, route: &ExecRoute) -> bool {
        let script =
            format!("curl -fsS --max-time 5 http://127.0.0.1:{NODE_PORT}/health >/dev/null");
        route
            .provider
            .exec(&route.machine, &script, None, Duration::from_secs(15))
            .await
            .is_ok_and(|out| out.success())
    }

    /// Send `request`, an `op` call, over `route`, and read its JSON
    /// answer as [`NodeClient::read`] does.
    pub(super) async fn read_over_exec<T: DeserializeOwned>(
        &self,
        route: &ExecRoute,
        op: &'static str,
        request: reqwest::RequestBuilder,
    ) -> CloudResult<T> {
        let call = self.exec_call(op, request)?;
        let out = route
            .provider
            .exec(&route.machine, &call.script, Some(call.stdin), call.timeout)
            .await
            .map_err(|err| self.fail(op, format!("over boxd exec: {err}")))?;
        if !out.success() {
            let why = out.stderr_tail(300);
            return Err(self.fail(
                op,
                format!(
                    "the node didn't answer on its machine (curl exited {}: {why})",
                    out.exit_code
                ),
            ));
        }
        let stdout = out.stdout_text();
        let Some((status, body)) = parse_answer(&stdout) else {
            return Err(self.fail(op, "the node's answer over exec had no status"));
        };
        if !status.is_success() {
            return Err(self.fail(op, failure_text(self.node(), status, body)));
        }
        serde_json::from_str(body).map_err(|err| self.fail(op, err))
    }

    /// `request` as a loopback script and its stdin.
    fn exec_call(
        &self,
        op: &'static str,
        request: reqwest::RequestBuilder,
    ) -> CloudResult<ExecCall> {
        let request = request
            .build()
            .map_err(|err| self.fail(op, format!("could not build the call: {err}")))?;
        let url = request.url();
        let path = match url.query() {
            Some(query) => format!("{}?{query}", url.path()),
            None => url.path().to_string(),
        };
        let body = request
            .body()
            .and_then(reqwest::Body::as_bytes)
            .map(<[u8]>::to_vec);
        let timeout = request.timeout().copied().unwrap_or(EXEC_CALL_TIMEOUT);
        let script = loopback_script(request.method().as_str(), &path, body.is_some(), timeout)
            .ok_or_else(|| self.fail(op, "the call's path can't be sent over exec"))?;
        let mut stdin = self.token().expose().as_bytes().to_vec();
        stdin.push(b'\n');
        stdin.extend(body.unwrap_or_default());
        Ok(ExecCall {
            script,
            stdin,
            // Room for exec itself beyond curl's own limit.
            timeout: timeout + Duration::from_secs(15),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_reads_the_token_from_stdin_never_the_command_line() {
        let script = loopback_script("POST", "/v1/sync/seal/ab12", false, Duration::from_secs(30))
            .expect("a script");
        assert!(script.starts_with("IFS= read -r t;"), "{script}");
        assert!(script.contains("Bearer $t"));
        assert!(script.contains("-X POST"));
        assert!(script.contains("'http://127.0.0.1:8080/v1/sync/seal/ab12'"));
        assert!(!script.contains("--data-binary"), "no body");
        let with_body = loopback_script("PUT", "/v1/x?a=1", true, Duration::from_secs(5)).unwrap();
        assert!(with_body.contains("--data-binary @-"));
    }

    #[test]
    fn a_path_with_a_quote_is_refused() {
        assert!(loopback_script("GET", "/a'b", false, EXEC_CALL_TIMEOUT).is_none());
        assert!(loopback_script("get", "/a", false, EXEC_CALL_TIMEOUT).is_none());
    }

    #[test]
    fn the_answer_is_its_body_then_its_status() {
        assert_eq!(
            parse_answer("{\"head_seq\":3}\n200"),
            Some((StatusCode::OK, "{\"head_seq\":3}"))
        );
        assert_eq!(
            parse_answer("\n404").map(|(s, _)| s),
            Some(StatusCode::NOT_FOUND)
        );
        assert!(parse_answer("no status").is_none());
    }
}
