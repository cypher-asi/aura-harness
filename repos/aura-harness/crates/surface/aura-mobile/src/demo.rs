//! Local fixture for working on the real compact view without a cloud account.
use aura_client::{Account, Action, Approval, Conversation, Location, Message};
use std::collections::BTreeMap;

pub(super) fn account() -> Account {
    let id = "coordinator".to_owned();
    let chat = Conversation {
        name: "Coordinator".into(),
        messages: vec![
            Message { at_ms:None, author:"You".into(),text:"Check whether the mobile build is ready.".into() },
            Message { at_ms:None, author:"AURA".into(),text:"The desktop preview and iPhone share a renderer. I’m ready to run the integration tests.".into() },
        ],
        approvals:BTreeMap::from([("verify".into(),Approval{tool:"Run tests".into(),description:"cargo test -p aura-client".into()})]),
        ..Default::default()
    };
    Account {
        coordinator: id.clone(),
        location: Some(Location::Cloud),
        channels: vec![
            (
                "engineering",
                "Engineering",
                &id,
                "Mobile builds and release work",
            ),
            (
                "design",
                "Design studio",
                &"design-lead".to_string(),
                "Interface studies and feedback",
            ),
        ]
        .into_iter()
        .map(
            |(slug, title, agent, description)| aura_client::ChannelSummary {
                id: slug.into(),
                slug: slug.into(),
                title: title.into(),
                description: description.into(),
                coordinator_id: agent.clone(),
                ..Default::default()
            },
        )
        .collect(),
        agents: BTreeMap::from([
            (id, chat),
            (
                "design-lead".into(),
                Conversation {
                    name: "Design lead".into(),
                    ..Default::default()
                },
            ),
        ]),
        ..Default::default()
    }
}

pub(super) fn apply(chat: &mut Conversation, action: Action) {
    match action {
        Action::Send { text, .. } => {
            chat.messages.push(Message {
                at_ms: None,
                author: "You".into(),
                text,
            });
            chat.messages.push(Message {
                at_ms: None,
                author: "Preview".into(),
                text: "Message received in the desktop fixture.".into(),
            });
            chat.draft.text.clear();
            chat.draft.uploads.clear();
            chat.draft.version += 1;
        }
        Action::SaveDraft { text, uploads, .. } => {
            chat.draft.text = text;
            chat.draft.uploads = uploads;
            chat.draft.version += 1;
        }
        Action::Respond { request, allow } => {
            if let Some(approval) = chat.approvals.remove(&request) {
                chat.messages.push(Message {
                    at_ms: None,
                    author: approval.tool,
                    text: if allow { "Approved" } else { "Denied" }.into(),
                });
            }
        }
        Action::Cancel => chat.busy = false,
        Action::Queue { .. } | Action::OpenChannel { .. } | Action::Open | Action::Place { .. } => {
        }
    }
}
