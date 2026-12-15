//! Who mail a node sends the hub may say it is from.
//!
//! # Invariants
//!
//! - Mail that comes over a machine's link is from that machine: its
//!   `from_node` is the node holding the link's agent, and its sender is
//!   an agent that node holds, or one spawned on that machine (named in
//!   its record or its process list, and filed as its placed agent). Mail
//!   naming anyone else as its sender, another machine's agent, one of
//!   the hub's own or an id the hub doesn't know, is refused and never
//!   delivered or filed (`docs/cloud-isolation.md` I5).
//! - The sender's display name is the directory's for an agent it holds;
//!   a name the node gives for any other is flattened to one short line,
//!   so it can't add lines to the prompt it is shown in.

use aura_core_protocol::cloud::MeshMail;

use super::super::CloudHub;
use crate::names;

/// Longest sender name taken from a node, in characters.
const NAME_CHARS: usize = 80;

impl CloudHub {
    /// Why `mail`, which came over the link to `link`'s (hex) machine, may
    /// not be taken from the sender it names; `None` when it may.
    pub(in crate::hub) fn forged_sender(&self, link: &str, mail: &MeshMail) -> Option<String> {
        let Some(machine) = self.directory.holder(link) else {
            return Some(format!(
                "agent {} is held by no machine here",
                names::short_hex(link)
            ));
        };
        if mail.from_node != machine.node {
            return Some(format!(
                "mail from {} names node {} as its sender's",
                machine.node, mail.from_node
            ));
        }
        match self.directory.holder(&mail.from) {
            Some(sender) if sender.node != machine.node => Some(format!(
                "agent {} is not on {}, which sent mail as it",
                names::short_hex(&mail.from),
                machine.node
            )),
            Some(_) => None,
            None if self.spawned_on(link, &mail.from) => None,
            None => Some(format!(
                "agent {} is not known on {}, which sent mail as it",
                names::short_hex(&mail.from),
                machine.node
            )),
        }
    }

    /// The name `mail`'s sender is shown by: the directory's when it holds
    /// the sender, else the name the node gave, on one short line.
    pub(in crate::hub) fn sender_name(&self, mail: &MeshMail) -> String {
        match self.directory.holder(&mail.from) {
            Some(holder) => holder.name,
            None => flat_name(&mail.from_name),
        }
    }
}

/// `name` on one line, its whitespace collapsed, cut to [`NAME_CHARS`].
pub(in crate::hub) fn flat_name(name: &str) -> String {
    let flat = name.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.chars().take(NAME_CHARS).collect()
}
