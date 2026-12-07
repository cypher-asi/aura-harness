use super::Shared;
use aura_client::{Action, Command, Draft, Snapshot};
use aura_ui::UiEvent;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs::File, io::ErrorKind, path::Path, time::Duration};
use uuid::Uuid;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Journal {
    #[serde(default)]
    pub desired: aura_client::Location,
    pub owner: Option<String>,
    pub coordinator: Option<String>,
    pub drafts: BTreeMap<String, Draft>,
    accepted: BTreeMap<Uuid, Receipt>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Receipt {
    digest: String,
    /// Dispatch and the harness record are separate commits. After a service restart
    /// a retried execution must reconcile against history, never dispatch twice.
    dispatch_epoch: Option<Uuid>,
}

impl Journal {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        match File::open(path) {
            Ok(file) => Ok(serde_json::from_reader(file)?),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Missing account directory"))?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        #[cfg(unix)]
        File::open(dir)?.sync_all()?;
        Ok(())
    }
}

#[derive(Deserialize)]
pub(super) struct Cursor {
    after: Option<Uuid>,
}

pub(super) async fn snapshot(State(svc): State<Shared>, Query(cursor): Query<Cursor>) -> Response {
    let mut rx = svc.state.subscribe();
    let unchanged = cursor.after == Some(rx.borrow_and_update().revision);
    if unchanged
        && tokio::time::timeout(Duration::from_secs(20), rx.changed())
            .await
            .is_err()
    {
        return StatusCode::NO_CONTENT.into_response();
    }
    let snapshot: Snapshot = rx.borrow_and_update().clone();
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(snapshot),
    )
        .into_response()
}

pub(super) async fn command(
    State(svc): State<Shared>,
    Json(cmd): Json<Command>,
) -> Result<StatusCode, StatusCode> {
    let mut journal = svc.journal.lock().await;
    let digest = blake3::hash(&serde_json::to_vec(&cmd).map_err(|_| StatusCode::BAD_REQUEST)?)
        .to_hex()
        .to_string();
    if let Some(receipt) = journal.accepted.get(&cmd.id) {
        if receipt.digest != digest
            || receipt
                .dispatch_epoch
                .is_some_and(|epoch| epoch != svc.epoch)
        {
            return Err(StatusCode::CONFLICT);
        }
        return Ok(StatusCode::NO_CONTENT);
    }
    let mut next = journal.clone();
    let event = prepare(&svc, &cmd, &mut next)?;
    let reserved = match event {
        Some(event) => Some((
            svc.events
                .try_reserve()
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
            event,
        )),
        None => None,
    };
    next.accepted.insert(
        cmd.id,
        Receipt {
            digest,
            dispatch_epoch: reserved.is_some().then_some(svc.epoch),
        },
    );
    next.save(&svc.file)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    *journal = next;
    if let Some((slot, event)) = reserved {
        slot.send(event);
    }
    publish_command(&svc, &cmd, &journal);
    Ok(StatusCode::NO_CONTENT)
}

fn publish_command(svc: &Shared, cmd: &Command, journal: &Journal) {
    svc.state.send_modify(|s| {
        s.account.requested_location = journal.desired;
        if let Some(chat) = s.account.agents.get_mut(&cmd.agent) {
            if let Some(draft) = journal.drafts.get(&cmd.agent) {
                chat.draft.clone_from(draft);
            }
            if let Action::Respond { request, .. } | Action::AllowAlways { request } = &cmd.action {
                chat.approvals.remove(request);
            }
        }
        s.revision = Uuid::new_v4();
    });
}

#[allow(clippy::too_many_lines)] // Each account action is validated against the same snapshot.
fn prepare(svc: &Shared, cmd: &Command, next: &mut Journal) -> Result<Option<UiEvent>, StatusCode> {
    let view = svc.state.borrow();
    let conversation = view
        .account
        .agents
        .get(&cmd.agent)
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(match &cmd.action {
        Action::CreateChannel { slug, title } => {
            if cmd.agent != view.account.coordinator
                || title.trim().is_empty()
                || !aura_store_db::valid_slug(slug)
            {
                return Err(StatusCode::BAD_REQUEST);
            }
            if view.account.channels.iter().any(|c| &c.slug == slug) {
                return Err(StatusCode::CONFLICT);
            }
            Some(UiEvent::CreateChannel {
                slug: slug.clone(),
                title: title.trim().into(),
                description: String::new(),
                project_id: None,
                working_folder: None,
                placement: aura_ui::host::PlacementView::Cloud,
                target_branch: None,
                repo: Default::default(),
            })
        }
        Action::Configure(preference) => Some(
            preference
                .event(&cmd.agent)
                .map_err(|_| StatusCode::BAD_REQUEST)?,
        ),
        Action::ReviewPlan {
            channel,
            member,
            at_ms,
            expected_text,
            decision,
        } => {
            let account = &view.account;
            if !account
                .channels
                .iter()
                .any(|c| &c.id == channel && c.coordinator_id == cmd.agent)
            {
                return Err(StatusCode::NOT_FOUND);
            }
            let current = account.reviews.get(channel).into_iter().flatten().any(|r| {
                &r.member == member && r.at_ms == *at_ms && !r.revising && &r.text == expected_text
            });
            if !current {
                return Err(StatusCode::CONFLICT);
            }
            Some(UiEvent::ReviewPlan(aura_ui::events::PlanReviewAnswer {
                coordinator: cmd.agent.clone(),
                member: member.clone(),
                decision: decision.clone(),
            }))
        }
        Action::Queue { id, change } => {
            Some(queue_event(conversation, cmd.agent.clone(), *id, change)?)
        }
        Action::Place { target, proof } => {
            if !svc.host.owns(proof) {
                return Err(StatusCode::FORBIDDEN);
            }
            if cmd.agent != view.account.coordinator || conversation.busy {
                return Err(StatusCode::CONFLICT);
            }
            next.desired = *target;
            Some(super::placement::event(&cmd.agent, *target))
        }
        Action::SaveDraft {
            text,
            version,
            uploads,
        } => {
            aura_client::attachments(uploads).map_err(|_| StatusCode::BAD_REQUEST)?;
            update_draft(next, &cmd.agent, *version, text, uploads)?;
            None
        }
        Action::Send {
            text,
            draft_version,
            uploads,
        } => prepare_send(&view.account, cmd, next, text, *draft_version, uploads)?,
        Action::AllowAlways { request } => {
            if !conversation
                .approvals
                .get(request)
                .is_some_and(|r| !r.always.is_empty())
            {
                return Err(StatusCode::CONFLICT);
            }
            Some(UiEvent::ApproveAlways(request.clone()))
        }
        Action::Respond { request, allow } => Some(approval_event(conversation, request, *allow)?),
        Action::Cancel => Some(UiEvent::Cancel(cmd.agent.clone())),
        Action::OpenChannel { channel } => Some(UiEvent::OpenChannel(
            view.account
                .channels
                .iter()
                .find(|c| &c.id == channel && c.coordinator_id == cmd.agent)
                .ok_or(StatusCode::NOT_FOUND)?
                .id
                .clone(),
        )),
        Action::Open => Some(UiEvent::SelectAgent(cmd.agent.clone())),
    })
}

fn prepare_send(
    account: &aura_client::Account,
    cmd: &Command,
    next: &mut Journal,
    text: &str,
    draft_version: u64,
    uploads: &[aura_client::Upload],
) -> Result<Option<UiEvent>, StatusCode> {
    if cmd.agent == account.coordinator && account.location != Some(next.desired) {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let attachments = aura_client::attachments(uploads).map_err(|_| StatusCode::BAD_REQUEST)?;
    if text.trim().is_empty() && attachments.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let chips = attachments
        .iter()
        .map(|a| a.chip())
        .filter(|chip| !text.contains(chip))
        .collect::<Vec<_>>()
        .join(" ");
    let body = if chips.is_empty() {
        text.to_owned()
    } else if text.is_empty() {
        chips
    } else {
        format!("{text} {chips}")
    };
    update_draft(next, &cmd.agent, draft_version, "", &[])?;
    let channel = account
        .channels
        .iter()
        .any(|c| c.coordinator_id == cmd.agent);
    aura_client::composer::submission(&cmd.agent, body, attachments, channel)
        .map(Some)
        .map_err(|_| StatusCode::BAD_REQUEST)
}
fn update_draft(
    journal: &mut Journal,
    agent: &str,
    version: u64,
    text: &str,
    uploads: &[aura_client::Upload],
) -> Result<(), StatusCode> {
    let draft = journal.drafts.entry(agent.to_owned()).or_default();
    if draft.version != version {
        return Err(StatusCode::CONFLICT);
    }
    draft.version = version.checked_add(1).ok_or(StatusCode::CONFLICT)?;
    draft.text = text.to_owned();
    draft.uploads = uploads.to_vec();
    Ok(())
}

fn queue_event(
    conversation: &aura_client::Conversation,
    agent_id: String,
    id: u64,
    change: &aura_client::QueueChange,
) -> Result<UiEvent, StatusCode> {
    use aura_client::QueueChange;
    let entry = conversation
        .queue
        .iter()
        .find(|q| q.id == id)
        .ok_or(StatusCode::CONFLICT)?;

    Ok(match change {
        QueueChange::Send => UiEvent::SendQueuedItemNow { agent_id, id },
        QueueChange::Remove => UiEvent::RemoveQueued { agent_id, id },
        QueueChange::Move { index } => UiEvent::MoveQueued {
            agent_id,
            id,
            to: *index,
        },
        QueueChange::Edit { text } if entry.editable && !text.trim().is_empty() => {
            UiEvent::EditQueued {
                agent_id,
                id,
                text: text.clone(),
                attachments: vec![],
            }
        }
        QueueChange::Edit { .. } => return Err(StatusCode::BAD_REQUEST),
    })
}

fn approval_event(
    chat: &aura_client::Conversation,
    request: &str,
    allow: bool,
) -> Result<UiEvent, StatusCode> {
    if !chat.approvals.contains_key(request) {
        return Err(StatusCode::CONFLICT);
    }
    Ok(if allow {
        UiEvent::Approve(request.to_owned())
    } else {
        UiEvent::Deny(request.to_owned())
    })
}
