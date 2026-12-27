//! Installed nodes keep their signed process and release. A superficially
//! correct clone can be refused solely because Git expands the image alias.
//! The node still validates the checkout and live lease on the one retry.

use super::{dispatch::http_status, readiness, Selection};
use crate::cloud_hubs::{BoxdError, ExecOut};
use std::time::Duration;

const LAYOUT: &str = include_str!("checkout.sh");

fn refused_before_staging(out: &ExecOut) -> bool {
    out.exit_code == 22
        && http_status(&out.stderr) == Some(409)
        && out.stdout == b"wrong managed clone or target"
}

impl Selection<'_> {
    pub(super) async fn call_node(
        &self,
        id: &str,
        call: &str,
        body: &str,
        pin: Option<&str>,
    ) -> Result<ExecOut, BoxdError> {
        let send = || {
            self.hubs.boxd.exec(
                id,
                call,
                Some(body.as_bytes().to_vec()),
                Duration::from_secs(42),
            )
        };
        let started = tokio::time::Instant::now();
        let answer = send().await?;
        let req = &self.request;
        if pin.is_none()
            || req.process_id.as_deref() != pin
            || req.instance_id.as_deref() != Some(id)
        {
            return Ok(answer);
        }
        if readiness::first_page(req) {
            return readiness::wait_for_claim(answer, started, send).await;
        }
        // A lost response, unknown refusal, wrong owner or unpinned probe
        // can never cause a second mutating request. Only a verified device
        // may stage, and the original instance and process must still match.
        if req.action == "stage" && refused_before_staging(&answer) {
            let expected = format!(
                "https://github.com/{}.git\n{}\n",
                req.repository, req.target
            );
            if matches!(self.exec(id, LAYOUT, Some(expected.into_bytes()), 5).await,
                Ok(out) if out == b"ready\n")
            {
                tracing::info!(parent: None, runner_trace = self.runner_trace, "verified runner checkout layout updated");
                return send().await;
            }
        }
        Ok(answer)
    }
}

#[cfg(test)]
#[path = "checkout_tests.rs"]
mod tests;
