//! Getting a member's post into its channel: who may post, the harness's
//! own posts (a task's result, a merge outcome) queued and flushed in
//! order, and the post itself.

use super::{lead_of, merge_line, screen, Pending};
use crate::event_loop::inbox::member_channel;
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_types::AgentId;
use aura_exec_merge_queue::MergeEntry;
use std::sync::Arc;
use tracing::{debug, warn};

/// Whether `agent` posts in its channel's chat this way: a joined member
/// that is neither the channel's coordinator nor a lead, nor a member's
/// subagent. Reads the channel store synchronously, as the turn's
/// `<channel>` block does.
pub(crate) fn may_post(hub: &AgentHub, agent: AgentId) -> bool {
    lock(&hub.channel_members).contains(&agent)
        && !super::super::runs_members_agent(hub, agent)
        && member_channel(hub, agent).is_some()
}

/// After `member`'s turn answered an assignment with `report`: queue the
/// post of its result ([`lead_of`]) when it follows the rule and is news.
/// Returns what is posted, for the report's reader not to repeat.
pub(crate) fn result_post(hub: &Arc<AgentHub>, member: AgentId, report: &str) -> Option<String> {
    if !may_post(hub, member) {
        return None;
    }
    let text = screen(&lead_of(report)?).ok()?;
    if !hub.channel_chat.surfaced.claim(member, &text) {
        debug!(member = %member.to_hex(), "A result the channel has already; not posted again");
        return None;
    }
    queue_post(hub, member, text.clone());
    Some(text)
}

/// `entry`, which `member` pushed, ended in the queue into `target`:
/// queue the post saying how ([`merge_line`]), once.
pub(crate) fn merge_post(hub: &Arc<AgentHub>, member: AgentId, entry: &MergeEntry, target: &str) {
    let Some(text) = merge_line(entry, target) else {
        return;
    };
    if may_post(hub, member) && hub.channel_chat.surfaced.claim(member, &text) {
        queue_post(hub, member, text);
    }
}

/// Post `text`, the harness's own line on `member`'s plan under review
/// (`factory::review`), in its channel now, under its name. Each is an
/// event of its own, so it isn't checked for repeats. Returns whether it
/// was posted.
pub(crate) async fn review_post(hub: &Arc<AgentHub>, member: AgentId, text: String) -> bool {
    may_post(hub, member) && post_now(hub, member, text).await
}

/// Queue `text`, already claimed, as `member`'s post, and flush the queue
/// when a runtime runs ([`flush`]).
fn queue_post(hub: &Arc<AgentHub>, member: AgentId, text: String) {
    hub.channel_chat.surfaced.push(Pending { member, text });
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let hub = Arc::clone(hub);
        runtime.spawn(async move { flush(&hub).await });
    }
}

/// Store and show every queued post, oldest first; one flush runs at a
/// time, so they go out in order.
pub(crate) async fn flush(hub: &Arc<AgentHub>) {
    let surfaced = &hub.channel_chat.surfaced;
    let _one_at_a_time = surfaced.flushing.lock().await;
    while let Some(pending) = surfaced.pop() {
        post_now(hub, pending.member, pending.text).await;
    }
}

/// Store `text` as `member`'s post in its channel and show it in the
/// channel's chat. Returns whether it was stored; why not is logged.
pub(super) async fn post_now(hub: &Arc<AgentHub>, member: AgentId, text: String) -> bool {
    let read = {
        let hub = Arc::clone(hub);
        tokio::task::spawn_blocking(move || member_channel(&hub, member)).await
    };
    let Ok(Some((channel_id, coordinator, _))) = read else {
        warn!(member = %member.to_hex(), "A member's post found no channel; dropped");
        return false;
    };
    super::super::chat::post_from_member(hub, &channel_id, (coordinator, member), text).await
}
