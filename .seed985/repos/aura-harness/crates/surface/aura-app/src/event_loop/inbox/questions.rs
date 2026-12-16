//! Coordinator questions share the normal durable inbox. A reserved subject
//! travels unchanged from a machine, which cannot use a hub-local tool.
//! It is not authority: the sender must still reach the original requester
//! and own the exact open request. Removing it races turn-end under one lock.

use super::*;

pub(super) async fn archived(hub: &Arc<AgentHub>, caller: AgentId, target: &str) -> Option<String> {
    let (id, code) = archived_member(hub, caller, target).await.ok()?;
    let report = lock(&hub.inbox.state)
        .reports
        .get(&id)
        .map(|(_, text)| text.clone());
    let detail = report
        .as_deref()
        .unwrap_or("No report recorded here; a final reply may still be in transit.");
    Some(format!("Undeliverable: {code} is archived. Check the inbox or MEMBERS > ARCHIVED; restore before messaging again. Last report: {detail}"))
}

/// The receipt describes filing, never a read acknowledgement. Steering
/// may fall back to the queue if the turn closes before the loop delivers.
pub(super) fn send(
    hub: &AgentHub,
    circle: &Circle,
    peer: &Peer,
    letter: Letter<'_>,
) -> Result<Option<String>, String> {
    if let Some(id) = letter
        .subject
        .and_then(|s| s.trim().strip_prefix("inbox-answer:"))
    {
        return answer(hub, circle, peer, letter, id).map(Some);
    }
    let to = peer.agent.agent_id;
    if !circle.coordinates() || peer.relation != Relation::Member || !peer.agent.answers() {
        return send_letter(hub, circle, peer, letter).map(|_| None);
    }
    if hub.inbox.is_stopped(to) {
        return Err(format!(
            "Undeliverable: {} is stopped; assign new work first",
            peer.agent.short()
        ));
    }
    if lock(&hub.registry)
        .find(to)
        .is_none_or(|a| a.archived || a.removed)
    {
        return Err(format!(
            "Undeliverable: {} was archived or removed; check the inbox for its report",
            peer.agent.short()
        ));
    }
    let sent = send_letter(hub, circle, peer, letter)?;
    let status = if hub.is_working(to) {
        match sent.mode {
            DeliveryMode::Queue => "queued behind current work",
            DeliveryMode::Interrupt => "accepted for interrupt",
            DeliveryMode::Inject if aura_exec_tools::has_running_command(&to.to_hex()) => {
                "accepted; blocked on a running command until the next safe step"
            }
            DeliveryMode::Inject if hub.mode_of(to) == aura_ui::PermissionMode::Plan => {
                "accepted; mid-turn replies blocked by Plan mode until the report"
            }
            DeliveryMode::Inject => {
                "accepted for the next safe step (may wait for a tool or queue if the turn closes)"
            }
        }
    } else {
        "accepted for delivery"
    };
    Ok(Some(format!(
        "Request {} {status}. Answer pending; it will arrive automatically. Do not poll or resend.",
        sent.id
    )))
}

fn answer(
    hub: &AgentHub,
    circle: &Circle,
    peer: &Peer,
    letter: Letter<'_>,
    id: &str,
) -> Result<String, String> {
    if !letter.refs.is_empty() || letter.text.trim().is_empty() {
        return Err("An inbox answer needs nonempty text without files".into());
    }
    let from = &circle.me;
    let to = peer.agent.agent_id;
    let reply_id = new_id();
    let owed = claim(hub, from.agent_id, to, id, &reply_id, letter.delivery)?;
    let kind = InboxKind::Reply;
    let header = inbox::header(kind, &reply_id, from.short(), &from.name, &owed.subject);
    let body = inbox::quote_body(&answers::capped(letter.text, answers::REPLY_CHARS));
    let notice = Notice {
        to,
        shown: shown(&header),
        prompt: format!("{header}\n\nAnswer to request {id}:\n{body}"),
        inbox: Some(kind),
        topic: None,
        urgent: false,
    };
    saved::send(hub, notice).map_err(|()| "the terminal is shutting down")?;
    hub.post_mail(mail_view(
        kind,
        &owed.thread,
        &owed.subject,
        (from, &peer.agent),
        letter.text,
    ));
    Ok(format!(
        "Answer to {id} accepted. Continue your work; no further reply needed."
    ))
}

/// Only one of this path and the turn-end answer can take a request.
fn claim(
    hub: &AgentHub,
    from: AgentId,
    to: AgentId,
    id: &str,
    reply_id: &str,
    delivery: Option<DeliveryMode>,
) -> Result<Owed, String> {
    let mut state = lock(&hub.inbox.state);
    let Some((requests, index)) = state.owed.get_mut(&from).and_then(|requests| {
        let index = requests.iter().position(|o| {
            o.kind == InboxKind::Request
                && o.from == to
                && o.id == id
                && !o.withdrawn
                && o.todo.is_none()
        })?;
        Some((requests, index))
    }) else {
        return Err("No matching open question; it may already be answered. Do not resend.".into());
    };
    let owed = requests.remove(index);
    let requests_empty = requests.is_empty();
    if delivery != Some(DeliveryMode::Queue) {
        state
            .deliveries
            .insert(reply_id.to_string(), DeliveryMode::Inject);
    }
    if requests_empty {
        state.owed.remove(&from);
    }
    Ok(owed)
}
