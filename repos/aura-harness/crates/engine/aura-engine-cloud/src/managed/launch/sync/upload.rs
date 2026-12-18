//! Probe before every POST, including the first. The node owns the offset:
//! sending bytes to the network is not evidence they reached the workspace.
use crate::delta::{HistoryBundle, SEED_IDLE, SEED_LIMIT, SEED_PATH};
use crate::hub::node_client::NodeClient;
use crate::{CloudError, CloudResult};
use std::time::Duration;
use tokio::time::{sleep, timeout_at, Instant};

const UPLOAD_OP: &str = "initialize managed workspace";

enum Receipt {
    Offset(usize),
    Done,
    Retry,
}

fn timed_out(node: &NodeClient) -> CloudError {
    node.fail(
        UPLOAD_OP,
        "workspace upload timed out; check node connectivity and retry placement on a fresh slot",
    )
}

pub(crate) async fn upload(
    node: &NodeClient,
    bundle: HistoryBundle,
    branch: &str,
) -> CloudResult<()> {
    let start = Instant::now();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| node.fail(UPLOAD_OP, "HTTP client unavailable"))?;
    let bytes = bytes::Bytes::from(bundle.bytes);
    let source = bytes.clone();
    let hash = tokio::task::spawn_blocking(move || blake3::hash(&source).to_hex());
    let digest = timeout_at(start + SEED_IDLE, hash)
        .await
        .map_err(|_| timed_out(node))?
        .map_err(|_| node.fail(UPLOAD_OP, "could not hash workspace bundle"))?;
    let url = format!("{}{SEED_PATH}", node.base());
    let request = |offset: Option<usize>| {
        let req = match offset {
            Some(n) => client
                .post(&url)
                .header("x-aura-offset", n)
                .body(bytes.slice(n..)),
            None => client.get(&url).header("cache-control", "no-store"),
        }
        .bearer_auth(node.token().expose())
        .header("x-aura-commit", &bundle.commit)
        .header("x-aura-branch", branch)
        .header("x-aura-size", bytes.len())
        .header("x-aura-digest", digest.as_str());
        let commit = &bundle.commit;
        let size = bytes.len();
        async move { receipt(node, req.send().await, offset.is_none(), size, commit) }
    };
    transfer(node, start, request).await
}

// Never surface a transport error, response body, or echoed header.
fn receipt(
    node: &NodeClient,
    response: reqwest::Result<reqwest::Response>,
    status_probe: bool,
    size: usize,
    commit: &str,
) -> CloudResult<Receipt> {
    let response = match response {
        Ok(r) => r,
        Err(e) if e.is_builder() => {
            return Err(node.fail(UPLOAD_OP, "invalid workspace upload request"))
        }
        Err(_) => return Ok(Receipt::Retry),
    };
    match response.status().as_u16() {
        202 if status_probe => response
            .headers()
            .get("x-aura-offset")
            .and_then(|h| h.to_str().ok())
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n <= size)
            .map(Receipt::Offset)
            .ok_or_else(|| node.fail(UPLOAD_OP, "invalid workspace upload offset")),
        // A truncated request body can surface as HTTP 400, not a lost socket.
        400 if !status_probe => Ok(Receipt::Retry),
        423 | 502 | 503 | 504 => Ok(Receipt::Retry),
        204 if response.headers().get("x-aura-commit").map(|h| h.as_bytes()) == Some(commit.as_bytes()) => Ok(Receipt::Done),
        204 => Err(node.fail(UPLOAD_OP, "node did not confirm the requested commit; check the node build and retry placement on a fresh slot")),
        code => Err(status_error(node, code)),
    }
}

// Poll the same POST future throughout the attempt, even while a status GET
// is outstanding. Only node-confirmed progress can extend the idle deadline.
async fn transfer<F: std::future::Future<Output = CloudResult<Receipt>>>(
    node: &NodeClient,
    start: Instant,
    request: impl Fn(Option<usize>) -> F,
) -> CloudResult<()> {
    // A lost probe must not prevent later probes observing a healthy POST.
    let probe = || async {
        tokio::time::timeout(Duration::from_secs(10), request(None))
            .await
            .unwrap_or(Ok(Receipt::Retry))
    };
    let cap = start + SEED_LIMIT;
    let mut deadline = start + SEED_IDLE;
    let mut highest = 0;
    let mut backoff = Duration::from_millis(250);
    loop {
        let mut status = timeout_at(deadline, probe())
            .await
            .map_err(|_| timed_out(node))??;
        let mut post = None;
        loop {
            if Instant::now() >= deadline {
                return Err(timed_out(node));
            }
            match status {
                Receipt::Done => return Ok(()),
                Receipt::Retry => (),
                Receipt::Offset(n) => {
                    if n > highest {
                        highest = n;
                        deadline = cap.min(Instant::now() + SEED_IDLE);
                    }
                    post.get_or_insert_with(|| Box::pin(request(Some(n))));
                }
            }
            let Some(active) = &mut post else { break };
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(deadline) => return Err(timed_out(node)),
                result = active => match result? {
                    Receipt::Done => return Ok(()),
                    _ => break,
                },
                result = async { sleep(Duration::from_secs(3)).await; probe().await } => status = result?,
            }
        }
        timeout_at(deadline, sleep(backoff))
            .await
            .map_err(|_| timed_out(node))?;
        backoff = (backoff * 2).min(Duration::from_secs(3));
    }
}

fn status_error(node: &NodeClient, code: u16) -> CloudError {
    let hint = match code {
        401 | 403 => "check the node claim and its credentials",
        404 | 405 => "check that the node build supports managed workspace uploads",
        408 => "upload timed out; check node connectivity and retry placement on a fresh slot",
        409 => "check that the node workspace is empty and retry placement on a fresh slot",
        413 => "reduce the size of the bundled repository history",
        _ => "check node health and build compatibility before retrying placement",
    };
    node.fail(
        UPLOAD_OP,
        format!("workspace upload returned HTTP {code}; {hint}"),
    )
}

#[cfg(test)]
#[path = "upload_tests.rs"]
mod upload_tests;
