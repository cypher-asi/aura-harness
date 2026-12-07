//! An agent's `send_to_agent`, `list_agents` and `get_agent_state`
//! ([`PeerHooks`]), and the requests a channel member sends from its
//! cloud machine ([`MachineMail`]).

use super::*;
use crate::cloud::hub::{MailDesk, Reach};
use aura_engine::RemoteMail;
use std::fmt::Write as _;

/// What `list_agents` and `get_agent_state` say about `peer`.
pub(super) fn peer_row(hub: &AgentHub, peer: &Peer) -> serde_json::Value {
    let (owes, report) = {
        let state = lock(&hub.inbox.state);
        (
            state.owed.get(&peer.agent.agent_id).map_or(0, Vec::len),
            state.reports.get(&peer.agent.agent_id).cloned(),
        )
    };
    let working = hub.is_working(peer.agent.agent_id);
    let standing = crate::event_loop::standing::state_of(hub, peer.agent.agent_id);
    let mut row = serde_json::json!({
        "agent_id": peer.agent.agent_id.to_hex(),
        "code": peer.agent.code,
        "name": peer.agent.name,
        "definition": peer.agent.definition,
        "relation": peer.relation.as_str(),
        "working": working,
        "state": standing.state,
        "messages_to_answer": owes,
        "queued": hub.standing.queued(peer.agent.agent_id).unwrap_or(0),
    });
    if let Some(why) = standing.why {
        row["why"] = serde_json::json!(why);
    }
    if let Some((finished, text)) = report {
        row["last_report"] = serde_json::json!({ "finished": finished, "text": text });
    }
    add_troubles(hub, peer.agent.agent_id, &mut row);
    row
}

/// Most characters of a failed node update's reason a row quotes.
const UPDATE_WHY_CHARS: usize = 200;

/// Add to `row` what keeps `agent` from working as it should, when
/// anything does: its machine's node failed to update, its machine's disk
/// is low, or its calls run on zOS credits past a plan limit.
fn add_troubles(hub: &AgentHub, agent: AgentId, row: &mut serde_json::Value) {
    let status = &hub.status;
    if let Some(why) = status.update_failed(agent) {
        let why: String = why.chars().take(UPDATE_WHY_CHARS).collect();
        row["update_failed"] = serde_json::json!(why);
    }
    if let Some(free) = status.low_disk(agent) {
        row["low_disk"] = serde_json::json!(free);
    }
    if let Some(work) = crate::event_loop::checkpoints::work_json(hub, agent) {
        row["work"] = work;
    }
    let now = aura_core_types::time::now_ms() / 1000;
    if let Some(text) = status.plan_fallbacks.row_text(agent, now) {
        row["plan_fallback"] = serde_json::json!(text);
    }
}

fn unknown_agent(target: &str) -> String {
    format!("unknown agent '{target}'; call list_agents to see the agents you can reach")
}

/// [`unknown_agent`] for a caller in `circle`, listing the codes of the
/// peers it does reach: its channel's members first.
fn unknown_in(target: &str, circle: &Circle) -> String {
    if circle.peers.is_empty() {
        return unknown_agent(target);
    }
    let codes = |related: fn(Relation) -> bool| -> Vec<&str> {
        circle
            .peers
            .iter()
            .filter(|peer| related(peer.relation))
            .map(|peer| peer.agent.short())
            .collect()
    };
    let members = codes(|r| r != Relation::Project);
    let project = codes(|r| r == Relation::Project);
    let mut said = format!("unknown agent '{target}'");
    if !members.is_empty() {
        let _ = write!(
            said,
            "; the members of #{} are: {}",
            circle.slug(),
            members.join(", ")
        );
    }
    if !project.is_empty() {
        let _ = write!(said, "; in your project: {}", project.join(", "));
    }
    said.push_str(". Address them by code or agent id");
    said
}

/// Whether `error` says its target is unknown, so a better one may
/// replace it.
fn is_unknown(error: &str) -> bool {
    error.starts_with("unknown agent")
}

/// An agent's `send_to_agent`, `list_agents` and `get_agent_state`: they
/// reach its peers through their inboxes, and hand anything else to the
/// background agents' hooks when those run.
pub struct PeerHooks {
    link: HubLink,
    caller: AgentId,
    host: Option<Arc<AgentHooks>>,
}

impl PeerHooks {
    /// The hooks of `caller`'s tools, falling back to `host`.
    #[must_use]
    pub fn new(link: HubLink, caller: AgentId, host: Option<Arc<AgentHooks>>) -> Self {
        Self { link, caller, host }
    }

    async fn circle(&self) -> Option<(Arc<AgentHub>, Circle)> {
        let hub = self.link.hub()?;
        let circle = circle(&hub, self.caller).await?;
        Some((hub, circle))
    }

    /// Send `message` to the peer it names, about `subject`. `None` when
    /// it names no peer.
    async fn send_to_peer(
        &self,
        message: &AgentMessage<'_>,
        subject: Option<&str>,
    ) -> Option<Result<(), String>> {
        let (hub, circle) = self.circle().await?;
        let peer = circle.find(message.target_agent_id)?;
        let refs = match crate::event_loop::uploads::forwarded(
            &hub,
            circle.me.agent_id,
            message.content,
            message.attachments.as_ref(),
        )
        .await
        {
            Ok(refs) => refs,
            Err(problem) => return Some(Err(problem)),
        };
        let letter = Letter {
            refs: &refs,
            subject,
            delivery: message.delivery,
            ..Letter::new(InboxKind::Request, message.content)
        };
        let sent = send_letter(&hub, &circle, peer, letter).map(|_| ());
        // The sender is told it went once it is on disk.
        if sent.is_ok() {
            super::saved::persist(&hub).await;
        }
        Some(sent)
    }

    /// The error for a `target` neither the caller's peers nor its host
    /// know: the peers' codes when it has a circle, else `error` as it is.
    async fn unknown(&self, target: &str, error: String) -> String {
        match self.circle().await {
            Some((_, circle)) if !circle.peers.is_empty() => unknown_in(target, &circle),
            _ => error,
        }
    }

    fn host(&self, target: &str) -> Result<&AgentHooks, String> {
        self.host.as_deref().ok_or_else(|| unknown_agent(target))
    }
}

#[async_trait]
impl AgentControlHook for PeerHooks {
    async fn model_picker(&self, id: Option<&str>) -> Result<serde_json::Value, String> {
        let hub = self
            .link
            .hub()
            .ok_or("model picker unavailable: no live app")?;
        let picker = hub
            .loop_work
            .picker
            .get()
            .ok_or("model picker unavailable: no live event loop")?;
        let (reply, answer) = tokio::sync::oneshot::channel();
        picker
            .send(crate::event_loop::run::PickerAsk {
                caller: self.caller,
                id: id.map(str::to_owned),
                reply,
            })
            .map_err(|_| "model picker unavailable: event loop closed")?;
        answer
            .await
            .map_err(|_| "model picker unavailable: event loop dropped reply")?
    }

    async fn deliver_message(&self, message: AgentMessage<'_>) -> Result<(), String> {
        self.deliver_message_in_thread(message, None).await
    }

    async fn deliver_message_in_thread(
        &self,
        message: AgentMessage<'_>,
        subject: Option<&str>,
    ) -> Result<(), String> {
        let target_agent_id = message.target_agent_id;
        if let Some(sent) = self.send_to_peer(&message, subject).await {
            return sent;
        }
        let sent = match self.host.as_deref() {
            Some(host) => host.deliver_message_in_thread(message, subject).await,
            None => Err(unknown_agent(target_agent_id)),
        };
        match sent {
            Err(error) if is_unknown(&error) => Err(self.unknown(target_agent_id, error).await),
            other => other,
        }
    }

    async fn lifecycle(
        &self,
        target_agent_id: &str,
        parent_agent_id: Option<&str>,
        originating_user_id: Option<&str>,
        action: &str,
    ) -> Result<(), String> {
        self.host(target_agent_id)?
            .lifecycle(
                target_agent_id,
                parent_agent_id,
                originating_user_id,
                action,
            )
            .await
    }

    async fn delegate_task(
        &self,
        target_agent_id: &str,
        parent_agent_id: Option<&str>,
        originating_user_id: Option<&str>,
        task: &str,
        context: Option<&serde_json::Value>,
        model: Option<&str>,
    ) -> Result<(), String> {
        let text = match context {
            Some(context) => format!("{task}\n\nContext: {context}"),
            None => task.to_string(),
        };
        let message = AgentMessage::new(target_agent_id, &text);
        if let Some(sent) = self.send_to_peer(&message, None).await {
            return sent;
        }
        self.host(target_agent_id)?
            .delegate_task(
                target_agent_id,
                parent_agent_id,
                originating_user_id,
                task,
                context,
                model,
            )
            .await
    }
}

/// Whom `agent`, a channel member, reaches from its cloud machine: its
/// peers here, by the names they go by here. `None` for an agent in no
/// channel, which mails its machine's project as before.
pub(crate) async fn reach_of(hub: &Arc<AgentHub>, agent: AgentId) -> Option<Vec<Reach>> {
    if !lock(&hub.channel_members).contains(&agent) {
        return None;
    }
    let circle = circle(hub, agent).await?;
    Some(reach(&circle))
}

/// [`reach_of`] for each of `agents` it has a reach for, in one call off
/// the async runtime that reads each of their channels once
/// ([`circles_of`]).
pub(crate) async fn reach_of_each(
    hub: &Arc<AgentHub>,
    agents: Vec<AgentId>,
) -> Vec<(AgentId, Vec<Reach>)> {
    let hub = Arc::clone(hub);
    let circles = tokio::task::spawn_blocking(move || {
        let members: Vec<AgentId> = {
            let in_channels = lock(&hub.channel_members);
            agents
                .into_iter()
                .filter(|agent| in_channels.contains(agent))
                .collect()
        };
        circles_of(&hub, &members)
    })
    .await;
    match circles {
        Ok(circles) => circles
            .into_iter()
            .map(|(agent, circle)| (agent, reach(&circle)))
            .collect(),
        Err(error) => {
            warn!(%error, "Could not look up the channel members' peers");
            Vec::new()
        }
    }
}

/// The peers in `circle`, by the names they go by here.
fn reach(circle: &Circle) -> Vec<Reach> {
    let reach = circle.peers.iter().map(|peer| Reach {
        agent_id: peer.agent.agent_id,
        name: peer.agent.full(),
    });
    reach.collect()
}

/// Bring the reach of every channel member placed on `cloud` up to date
/// ([`reach_of_each`]), so the requests each sends its peers go through
/// the inbox here, never straight to a peer's machine. A reach is
/// otherwise set only as its member's turn starts, and lives only as long
/// as the hub: a hub started since, or a member who joined meanwhile,
/// would leave its mail outside the inbox.
pub(crate) async fn refresh_reach(hub: &Arc<AgentHub>, cloud: &crate::cloud::CloudHub) {
    let placed: Vec<AgentId> = lock(&hub.channel_members)
        .iter()
        .copied()
        .filter(|member| cloud.is_placed(*member))
        .collect();
    if placed.is_empty() {
        return;
    }
    for (member, peers) in reach_of_each(hub, placed).await {
        cloud.set_reach(member, peers);
    }
}

/// The requests a channel member sends from its cloud machine to the
/// agents it reaches ([`reach_of`]), filed as its `send_to_agent` here
/// files them.
pub(crate) struct MachineMail(pub(crate) Weak<AgentHub>);

#[async_trait]
impl MailDesk for MachineMail {
    async fn file(&self, mail: RemoteMail) -> Result<(), String> {
        let hub = self.0.upgrade().ok_or("the terminal is shutting down")?;
        let to = mail.to.to_hex();
        let circle = circle(&hub, mail.from).await;
        let peer = circle
            .as_ref()
            .and_then(|circle| Some((circle, circle.find(&to)?)));
        let Some((circle, peer)) = peer else {
            warn!(from = %mail.from.to_hex(), %to, "A cloud member mailed an agent it doesn't reach");
            return Err(circle
                .as_ref()
                .map_or_else(|| unknown_agent(&to), |circle| unknown_in(&to, circle)));
        };
        let subject = Some(mail.subject.as_str()).filter(|subject| !subject.is_empty());
        let refs = crate::event_loop::uploads::forwarded(
            &hub,
            mail.from,
            &mail.text,
            mail.attachments.as_ref(),
        )
        .await?;
        let letter = Letter {
            subject,
            refs: &refs,
            ..Letter::new(InboxKind::Request, &mail.text)
        };
        let sent = send_letter(&hub, circle, peer, letter);
        match &sent {
            Ok(_) => {
                hub.inbox
                    .refusals
                    .delivered((mail.from, mail.to), &mail.subject);
                // Its machine is acked once the mail is on disk here.
                super::saved::persist(&hub).await;
            }
            Err(error) => {
                warn!(from = %mail.from.to_hex(), %to, %error, "A cloud member's request was refused");
            }
        }
        sent.map(|_| ())
    }

    /// Its machine drops the ack, so the sender is told here, as a notice
    /// into its running turn or the prompt of its next one: once per
    /// recipient and subject, however often the mail is resent
    /// ([`super::refusals`]).
    fn refused(&self, mail: &RemoteMail, why: &str) {
        let Some(hub) = self.0.upgrade() else {
            return;
        };
        let now = std::time::Instant::now();
        if !hub
            .inbox
            .refusals
            .tell((mail.from, mail.to), &mail.subject, now)
        {
            tracing::debug!(from = %mail.from.to_hex(), to = %mail.to.to_hex(), "A refusal its sender was told already; not told again");
            return;
        }
        let to = lock(&hub.registry)
            .find(mail.to)
            .map_or_else(|| mail.to.to_hex(), |agent| Named::of(agent).full());
        if hub
            .notices
            .send(refusal(mail.from, &to, &mail.subject, why))
            .is_err()
        {
            warn!(from = %mail.from.to_hex(), %to, "A refusal after the event loop ended; dropped");
        }
    }
}

/// The notice telling `from` that its message to `to` about `subject`
/// was not delivered, `why`.
pub(super) fn refusal(from: AgentId, to: &str, subject: &str, why: &str) -> Notice {
    let about = if subject.trim().is_empty() {
        String::new()
    } else {
        format!(" about \"{}\"", subject.trim())
    };
    Notice {
        to: from,
        shown: format!("✉ Not delivered to {to}: {why}"),
        prompt: format!(
            "Your message to {to}{about} was not delivered: {why}. It did not reach them; \
             send it again once that is fixed, or tell whoever is waiting on it."
        ),
        inbox: None,
        topic: None,
        urgent: false,
    }
}

#[async_trait]
impl AgentReadHook for PeerHooks {
    async fn snapshot(&self, target_agent_id: &str) -> Result<serde_json::Value, String> {
        if let Some((hub, circle)) = self.circle().await {
            if let Some(peer) = circle.find(target_agent_id) {
                return Ok(peer_row(&hub, peer));
            }
        }
        self.host(target_agent_id)?.snapshot(target_agent_id).await
    }

    async fn list_agents(&self, org_id: Option<&str>) -> Result<serde_json::Value, String> {
        let mut agents = Vec::new();
        if let Some((hub, circle)) = self.circle().await {
            if self.host.is_none() {
                agents.push(serde_json::json!({
                    "agent_id": circle.me.agent_id.to_hex(),
                    "code": circle.me.code,
                    "name": circle.me.name,
                    "is_you": true,
                }));
            }
            agents.extend(circle.peers.iter().map(|peer| peer_row(&hub, peer)));
        }
        if let Some(host) = &self.host {
            match host.list_agents(org_id).await? {
                serde_json::Value::Array(more) => agents.extend(more),
                other => agents.push(other),
            }
        }
        Ok(serde_json::Value::Array(agents))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_loop::subagents::tests::fixture;

    #[test]
    fn a_healthy_members_row_gains_nothing_and_a_troubled_ones_says_why() {
        let fixture = fixture("unused");
        let agent = AgentId::generate();
        let healthy = serde_json::json!({"code": "RUS200", "state": "free"});
        let mut row = healthy.clone();
        add_troubles(&fixture.hub, agent, &mut row);
        assert_eq!(row, healthy);
        let free = Some("3 GB free".to_string());
        fixture.hub.status.set_low_disk(agent, free);
        add_troubles(&fixture.hub, agent, &mut row);
        assert_eq!(row["low_disk"], "3 GB free");
        assert_eq!(row.as_object().map(serde_json::Map::len), Some(3));
    }
}
