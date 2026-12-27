//! Git can record a handoff a poll before the standby observes it. Older
//! nodes check the held commit immediately and poll Git every 15 seconds.
//! Wait only for this specific refusal of a pinned, read-only first page.
//! Never replay a transfer, a stage, a mutation, or an ambiguous response.
use super::{dispatch::http_status, Request};
use crate::cloud_hubs::{BoxdError, ExecOut};
use std::{future::Future, time::Duration};
use tokio::time::{sleep, timeout_at, Instant};

pub(super) fn first_page(req: &Request) -> bool {
    req.action == "page"
        && req.epoch.is_some_and(|epoch| epoch > 0)
        && req.body["finished"].as_u64() == Some(0)
}

fn waiting(out: &ExecOut) -> bool {
    out.exit_code == 22
        && http_status(&out.stderr) == Some(409)
        && out.stdout == b"runner does not hold the requested live lease"
}

// The same command and instance are used throughout. All success paths
// still require dispatch's process, repository, owner and epoch checks.
pub(super) async fn wait_for_claim<F: Future<Output = Result<ExecOut, BoxdError>>>(
    answer: ExecOut,
    started: Instant,
    send: impl FnMut() -> F,
) -> Result<ExecOut, BoxdError> {
    let pauses = [1, 2, 4, 6, 7].map(Duration::from_secs);
    retry(answer, started + Duration::from_secs(28), send, &pauses).await
}

async fn retry<F: Future<Output = Result<ExecOut, BoxdError>>>(
    mut out: ExecOut,
    deadline: Instant,
    mut send: impl FnMut() -> F,
    pauses: &[Duration],
) -> Result<ExecOut, BoxdError> {
    for &pause in pauses {
        if !waiting(&out) || Instant::now() + pause >= deadline {
            break;
        }
        sleep(pause).await;
        if Instant::now() >= deadline {
            break;
        }
        let Ok(next) = timeout_at(deadline, send()).await else {
            break;
        };
        out = next?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::future::ready;

    fn pending() -> ExecOut {
        ExecOut {
            exit_code: 22,
            stderr: b"curl: (22) HTTP error\naura-http:409\n".to_vec(),
            stdout: b"runner does not hold the requested live lease".to_vec(),
        }
    }

    #[test]
    fn only_readiness_requests_can_wait() {
        let mut req: Request = serde_json::from_value(json!({
            "repository":"org/repo","repository_id":1,"target":"main","epoch":85,
            "action":"page","body":{"finished":0}
        }))
        .unwrap();
        assert!(first_page(&req));
        for action in [
            "stage",
            "probe",
            "refresh",
            "entries",
            "act",
            "drain",
            "release-if-drained",
        ] {
            req.action = action.into();
            assert!(!first_page(&req));
        }
        req.action = "page".into();
        req.body["finished"] = json!(1);
        assert!(!first_page(&req));
        req.body["finished"] = json!(0);
        req.epoch = None;
        assert!(!first_page(&req));
    }

    #[tokio::test]
    async fn first_normal_claim_ends_the_wait_and_returns_the_raw_reply() {
        let page = ExecOut {
            stdout: b"requires dispatch validation".to_vec(),
            ..Default::default()
        };
        let mut responses = [pending(), pending(), page.clone()].into_iter();
        let out = retry(
            pending(),
            Instant::now() + Duration::from_secs(2),
            || ready(Ok(responses.next().unwrap())),
            &[Duration::ZERO; 5],
        )
        .await
        .unwrap();
        assert_eq!(out, page);
        assert_eq!(responses.len(), 0);
    }

    #[tokio::test]
    async fn wrong_process_transport_ambiguous_body_and_expired_budget_do_not_retry() {
        let deadline = Instant::now() + Duration::from_secs(2);
        for other in [
            ExecOut {
                exit_code: 28,
                ..pending()
            },
            ExecOut {
                stderr: b"aura-http:403\n".to_vec(),
                ..pending()
            },
            ExecOut {
                stdout: b"managed runner process changed".to_vec(),
                ..pending()
            },
            ExecOut {
                stdout: b"runner does not hold the requested live lease\n".to_vec(),
                ..pending()
            },
            ExecOut::default(),
        ] {
            let out = retry(
                other.clone(),
                deadline,
                || ready(Ok(pending())),
                &[Duration::ZERO],
            )
            .await
            .unwrap();
            assert_eq!(out, other);
        }
        let out = wait_for_claim(pending(), Instant::now() - Duration::from_secs(30), || {
            ready(Ok(ExecOut::default()))
        })
        .await
        .unwrap();
        assert_eq!(out, pending());
    }

    #[tokio::test]
    async fn persistent_lease_refusal_stays_a_refusal() {
        let mut calls = 0;
        let out = retry(
            pending(),
            Instant::now() + Duration::from_secs(2),
            || {
                calls += 1;
                ready(Ok(pending()))
            },
            &[Duration::ZERO; 5],
        )
        .await
        .unwrap();
        assert_eq!(out, pending());
        assert_eq!(calls, 5);
    }
}
