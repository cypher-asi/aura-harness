//! One authenticated attempt against the assigned node. Never replay a restore or
//! checkpoint after a timeout: the node may have completed it without our receipt.
use std::{sync::LazyLock, time::Duration};

use aura_exec_tools::git_tool::checkpoint::{wip_ref, Report};

use super::node_client::NodeClient;
use crate::work_recovery::{WorkReply, WorkRequest, MAX_REPLY, WORK_PATH};
use crate::{CloudError, CloudResult};

const OP: &str = "managed workspace operation";

pub(super) async fn request(
    node: &NodeClient,
    operation: WorkRequest,
    timeout: Duration,
) -> CloudResult<WorkReply> {
    static HTTP: LazyLock<reqwest::Result<reqwest::Client>> = LazyLock::new(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
    });
    let client = HTTP
        .as_ref()
        .map_err(|_| node.fail(OP, "HTTP client unavailable"))?;
    let response = client
        .post(format!("{}{WORK_PATH}", node.base()))
        .bearer_auth(node.token().expose())
        .timeout(timeout)
        .json(&operation)
        .send()
        .await
        .map_err(|err| transport(node, &err))?;
    let reply = read_reply(node, response).await?;
    validate_reply(node, &operation, &reply)?;
    Ok(reply)
}

fn validate_reply(
    node: &NodeClient,
    operation: &WorkRequest,
    reply: &WorkReply,
) -> CloudResult<()> {
    // A successful save authorizes replacement. Reject even well-formed reports
    // that name another member's ref or omit the checkpoint object ID.
    if let (
        WorkRequest::Checkpoint { member, .. },
        WorkReply::Recovery {
            report: Report::Saved(saved),
        },
    ) = (operation, reply)
    {
        if saved.branch.is_empty()
            || saved.refname != wip_ref(member, &saved.branch)
            || !matches!(saved.sha.len(), 40 | 64)
            || !saved.sha.bytes().all(|b| b.is_ascii_hexdigit())
            || saved.sha.bytes().all(|b| b == b'0')
        {
            return Err(node.fail(OP, "invalid managed checkpoint receipt"));
        }
    }
    if !matches!(
        (operation, reply),
        (WorkRequest::Inspect { .. }, WorkReply::Inspection { .. })
            | (
                WorkRequest::Checkpoint { .. },
                WorkReply::Recovery {
                    report: Report::Saved(_) | Report::Failed(_)
                }
            )
            | (
                WorkRequest::Restore { .. },
                WorkReply::Recovery {
                    report: Report::Restore(_) | Report::Failed(_)
                }
            )
    ) {
        return Err(node.fail(OP, "reply does not match the workspace operation"));
    }
    Ok(())
}

async fn read_reply(node: &NodeClient, mut response: reqwest::Response) -> CloudResult<WorkReply> {
    match response.status().as_u16() {
        200 => {}
        404 | 405 | 501 => {
            return Err(node.fail(OP, "workspace operation unsupported; upgrade the node"))
        }
        401 | 403 => {
            return Err(node.fail(OP, "workspace authorization denied; check the node claim"))
        }
        412 => {
            return Err(node.fail(
                OP,
                "recovery requires the claimed origin and repository credentials",
            ))
        }
        408 | 504 => return Err(node.fail(OP, "workspace operation timed out")),
        code => return Err(node.fail(OP, format!("node returned HTTP {code}"))),
    }
    let too_large = || node.fail(OP, "workspace reply exceeds size limit");
    if response
        .content_length()
        .is_some_and(|n| n > MAX_REPLY as u64)
    {
        return Err(too_large());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| transport(node, &err))?
    {
        if chunk.len() > MAX_REPLY - body.len() {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| node.fail(OP, "malformed workspace reply"))
}

fn transport(node: &NodeClient, error: &reqwest::Error) -> CloudError {
    node.fail(
        OP,
        if error.is_timeout() {
            "workspace operation timed out"
        } else {
            "could not read workspace response from node"
        },
    )
}

#[cfg(test)]
mod tests;
