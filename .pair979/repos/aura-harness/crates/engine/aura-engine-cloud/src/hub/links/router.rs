//! The router the local host sends cloud agents' mail through.

use std::sync::Weak;

use crate::mesh::{global_thread, HUB_NODE};
use crate::names;
use aura_core_protocol::cloud::{MeshFrame, MeshMail, MeshMailKind};
use aura_core_types::time::now_ms;
use aura_core_types::AgentId;
use aura_engine::{MessageKind, RemoteMail, RemoteRouter};

use super::super::CloudHub;

/// [`RemoteRouter`] for this app's [`aura_engine::AgentHost`]: mail for a
/// cloud agent goes to its node.
pub(in crate::hub) struct HubRouter(pub(in crate::hub) Weak<CloudHub>);

impl RemoteRouter for HubRouter {
    fn name_of(&self, agent: AgentId) -> Option<String> {
        let hub = self.0.upgrade()?;
        let current = hub.current_owner();
        let me = names::owner_tag(&current);
        hub.directory
            .holder(&agent.to_hex())
            .filter(|holder| {
                holder.node != HUB_NODE && names::one_operator(&current, &holder.owner, &me)
            })
            .map(|holder| holder.name)
    }

    fn route(&self, mail: RemoteMail) -> Result<(), String> {
        let hub = self.0.upgrade().ok_or("the cloud hub stopped")?;
        let to = mail.to.to_hex();
        if !hub.directory.is_remote(&to) {
            return Err(format!("unknown agent {}", mail.to));
        }
        let current = hub.current_owner();
        let me = names::owner_tag(&current);
        let owner = hub.directory.owner_of(&to);
        if !owner
            .as_deref()
            .is_some_and(|owner| names::one_operator(&current, owner, &me))
        {
            return Err(format!("agent {} belongs to another user", mail.to));
        }
        let frame = MeshMail {
            id: hub.mail.next_id(),
            from_node: HUB_NODE.into(),
            thread: global_thread(HUB_NODE, &mail.thread.0),
            subject: mail.subject,
            from: mail.from.to_hex(),
            from_name: mail.from_name,
            to: to.clone(),
            kind: match mail.kind {
                MessageKind::Request => MeshMailKind::Request,
                MessageKind::Reply => MeshMailKind::Reply,
            },
            attachments: mail.attachments,
            text: mail.text,
            sent_ms: now_ms(),
        };
        hub.fleet.touch(&to);
        hub.forward(&to, MeshFrame::Mail(frame));
        Ok(())
    }

    fn peers(&self, _root: AgentId) -> Vec<serde_json::Value> {
        let Some(hub) = self.0.upgrade() else {
            return Vec::new();
        };
        let me = hub.current_owner();
        hub.placed()
            .into_iter()
            .filter(|(_, placed)| me.manages(&placed.owner()))
            .map(|(hex, placed)| {
                serde_json::json!({
                    "agent_id": hex,
                    "name": placed.name,
                    "node": placed.machine,
                    "placement": "cloud",
                })
            })
            .collect()
    }
}
