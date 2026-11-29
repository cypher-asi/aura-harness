//! What the load harness's agents send besides short replies, and the
//! builds that compete with them for the CPU.
//!
//! `AURA_LOAD_CONTENT` is a comma list of:
//!
//! * `code`: each cloud member's reply is a code block streaming four
//!   lines at a time, 2,000 lines before the block closes;
//! * `tools`: every tenth cloud member's tool steps write 256 KiB, its
//!   input streaming in for five seconds, and print 1 MiB;
//! * `mail`: 200 mails a second arrive in the INBOX;
//! * `long`: the first local members' chats hold 2,000 messages each
//!   before the run, so a switch to one shows a long chat;
//! * `resize`: the screen narrows and widens every second;
//! * `all`: each of them.
//!
//! `AURA_LOAD_BURN=N` keeps N processes busy, started as the agents'
//! commands are.

use crate::cloud::RemoteEvent;
use aura_core_types::{AgentId, Hash, PromptPayload, RecordEntry, Transaction, TransactionType};
use aura_store_db::{RocksStore, WriteStore};
use aura_ui::events::MailView;
use std::fmt::Write as _;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

/// How often a cloud member's stream sends text.
const STREAM_EVERY: Duration = Duration::from_millis(20);
/// Texts between tool steps of a reply in prose.
const PROSE_STEP_EVERY: u64 = 25;
/// Texts between tool steps of a reply in code: 2,000 lines.
const CODE_STEP_EVERY: u64 = 500;
/// Code lines in each text of a reply in code.
const CODE_LINES: usize = 4;
/// Bytes a large tool step writes.
const WRITE_BYTES: usize = 256 * 1024;
/// Input updates of a large tool step, one each [`INPUT_EVERY`].
const INPUT_UPDATES: usize = 20;
/// Time between input updates of a large tool step: what the agent
/// loop's snapshot interval sends.
const INPUT_EVERY: Duration = Duration::from_millis(250);
/// Bytes a large tool step prints.
const PRINT_BYTES: usize = 1024 * 1024;
/// Mails arriving each second, with `mail`.
pub(super) const MAILS_PER_SECOND: u32 = 200;
/// Local members whose chats are long, with `long`.
const LONG_CHATS: usize = 10;
/// Turns, each a prompt and a reply, in a long chat.
const LONG_TURNS: usize = 1000;

/// What the run's agents send, from `AURA_LOAD_CONTENT`.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Content {
    pub(super) code: bool,
    pub(super) tools: bool,
    pub(super) mail: bool,
    pub(super) long: bool,
    pub(super) resize: bool,
}

impl Content {
    /// What `AURA_LOAD_CONTENT` names, or `default` while it is not set.
    pub(super) fn from_env_or(default: &str) -> Self {
        let named = std::env::var("AURA_LOAD_CONTENT");
        Self::named(named.as_deref().unwrap_or(default))
    }

    fn named(list: &str) -> Self {
        let mut content = Self::default();
        for name in list.split(',').map(str::trim) {
            let all = name == "all";
            content.code |= all || name == "code";
            content.tools |= all || name == "tools";
            content.mail |= all || name == "mail";
            content.long |= all || name == "long";
            content.resize |= all || name == "resize";
        }
        content
    }

    /// The names of what is on, for the report.
    pub(super) fn describe(self) -> String {
        let named = [
            (self.code, "code"),
            (self.tools, "tools"),
            (self.mail, "mail"),
            (self.long, "long"),
            (self.resize, "resize"),
        ];
        let on: Vec<&str> = (named.iter())
            .filter(|(on, _)| *on)
            .map(|(_, n)| *n)
            .collect();
        if on.is_empty() {
            "prose".to_string()
        } else {
            on.join(",")
        }
    }
}

/// One cloud member's turn: text every [`STREAM_EVERY`] and a tool step
/// now and then, until `stop`, then its end. A `large` member's steps
/// are large ones when the run has `tools`.
pub(super) async fn stream(
    tx: mpsc::Sender<RemoteEvent>,
    stop: Arc<AtomicBool>,
    content: Content,
    large: bool,
) {
    let step_every = if content.code {
        CODE_STEP_EVERY
    } else {
        PROSE_STEP_EVERY
    };
    let mut at = 0u64;
    while !stop.load(Ordering::Relaxed) {
        at += 1;
        let since_step = (at - 1) % step_every;
        let mut text = if content.code {
            code_text(at, since_step == 0)
        } else {
            format!("word{at} and some more of the reply ")
        };
        let step = since_step + 1 == step_every;
        if step && content.code {
            text.push_str("```\n");
        }
        if tx.send(RemoteEvent::Text(text)).await.is_err() {
            return;
        }
        if step {
            let sent = if large && content.tools {
                large_step(&tx, at).await
            } else {
                send_all(&tx, small_step(at)).await
            };
            if !sent {
                return;
            }
        }
        tokio::time::sleep(STREAM_EVERY).await;
    }
    let _ = tx.send(RemoteEvent::Done(Box::default())).await;
}

/// The `at`th text of a reply in code, opening its block when `opens`.
fn code_text(at: u64, opens: bool) -> String {
    let mut text = String::new();
    if opens {
        text.push_str("Here is the whole module:\n\n```rust\n");
    }
    for line in 0..CODE_LINES {
        let _ = writeln!(
            text,
            "    let value_{at}_{line} = compute(&input[{line}..], {at}).context(\"step {at}\")?;"
        );
    }
    text
}

/// A tool step reading a short file.
fn small_step(at: u64) -> Vec<RemoteEvent> {
    let id = format!("t{at}");
    vec![
        RemoteEvent::ToolStart {
            id: id.clone(),
            name: "read_file".into(),
        },
        RemoteEvent::ToolInput {
            id: id.clone(),
            input: r#"{"path":"src/main.rs"}"#.into(),
        },
        RemoteEvent::ToolResult {
            id,
            result: "fn main() {}\n".repeat(20),
            is_error: false,
        },
        RemoteEvent::ModelCallEnd,
    ]
}

/// A tool step writing [`WRITE_BYTES`], its input arriving as it grows
/// over [`INPUT_UPDATES`] updates, then printing [`PRINT_BYTES`]. Returns
/// whether the stream is still open.
async fn large_step(tx: &mpsc::Sender<RemoteEvent>, at: u64) -> bool {
    let id = format!("w{at}");
    let start = RemoteEvent::ToolStart {
        id: id.clone(),
        name: "write_file".into(),
    };
    if tx.send(start).await.is_err() {
        return false;
    }
    let line = "pub fn generated() -> usize { 42 }\n";
    let body = line.repeat(WRITE_BYTES / line.len());
    for update in 1..=INPUT_UPDATES {
        let so_far = &body[..body.len() * update / INPUT_UPDATES];
        let input = serde_json::json!({ "path": "src/generated.rs", "content": so_far });
        let event = RemoteEvent::ToolInput {
            id: id.clone(),
            input: input.to_string(),
        };
        if tx.send(event).await.is_err() {
            return false;
        }
        tokio::time::sleep(INPUT_EVERY).await;
    }
    let printed = "test generated::case ... ok\n";
    let end = [
        RemoteEvent::ToolResult {
            id,
            result: printed.repeat(PRINT_BYTES / printed.len()),
            is_error: false,
        },
        RemoteEvent::ModelCallEnd,
    ];
    send_all(tx, end).await
}

/// Send each of `events`. Returns whether the stream is still open.
async fn send_all(
    tx: &mpsc::Sender<RemoteEvent>,
    events: impl IntoIterator<Item = RemoteEvent>,
) -> bool {
    for event in events {
        if tx.send(event).await.is_err() {
            return false;
        }
    }
    true
}

/// Post [`MAILS_PER_SECOND`] mails between `coordinator` and `members`,
/// ten to a thread, until `stop`.
pub(super) async fn mail(
    hub: Arc<crate::event_loop::AgentHub>,
    coordinator: AgentId,
    members: Vec<AgentId>,
    stop: Arc<AtomicBool>,
) {
    let mut every = tokio::time::interval(Duration::from_secs(1) / MAILS_PER_SECOND);
    let mut sent = 0u64;
    while !stop.load(Ordering::Relaxed) && !members.is_empty() {
        every.tick().await;
        sent += 1;
        let member = members[usize::try_from(sent).unwrap_or(0) % members.len()];
        hub.post_mail(MailView {
            id: crate::event_loop::mail::next_mail_id(),
            thread_id: format!("load-{}", sent / 10),
            subject: format!("Report {}", sent / 10),
            from_id: member.to_hex(),
            from_name: format!("Member {}", sent % 100),
            to_id: coordinator.to_hex(),
            to_name: "Coordinator".to_string(),
            reply: !sent.is_multiple_of(10),
            text: "Done: the footer links to the changelog. ".repeat(20),
            sent_ms: sent,
        });
    }
}

/// Write [`LONG_TURNS`] turns into the records of the first
/// [`LONG_CHATS`] of `local`, before any of them has a session open.
pub(super) fn seed_long_chats(store: &RocksStore, local: &[(AgentId, String)]) {
    for &(agent, _) in local.iter().take(LONG_CHATS) {
        let mut prev: Option<Hash> = None;
        for turn in 0..LONG_TURNS {
            let seq = u64::try_from(turn * 2).unwrap_or(0) + 1;
            let prompt = PromptPayload::new(format!("Pass {turn}: what does the footer link to?"));
            let entries = [
                (TransactionType::UserPrompt, prompt.to_bytes()),
                (TransactionType::AgentMsg, long_reply(turn).into_bytes()),
            ];
            for (at, (kind, payload)) in entries.into_iter().enumerate() {
                let tx = Transaction::new_chained(agent, kind, payload, prev.as_ref());
                prev = Some(tx.hash);
                let entry = RecordEntry::builder(seq + at as u64, tx).build();
                store.append_entry_direct(agent, entry.seq, &entry).unwrap();
            }
        }
    }
}

/// A reply of a long chat: a heading, prose and a short code block.
fn long_reply(turn: usize) -> String {
    format!(
        "## Pass {turn}\n\nThe footer links to the changelog, and the changelog to each \
         release's notes. Nothing else on the page links out.\n\n```rust\nfn footer_{turn}() \
         -> &'static str {{\n    \"CHANGELOG.md\"\n}}\n```\n\nThat is all of it."
    )
}

/// Busy processes, started as the agents' commands are; killed when
/// dropped.
pub(super) struct Burn(Vec<Child>);

impl Burn {
    /// `AURA_LOAD_BURN` busy processes, started from the runtime's
    /// blocking threads as the agents' commands are, so they run at the
    /// priority a build does.
    pub(super) async fn start() -> Self {
        let count: usize = std::env::var("AURA_LOAD_BURN")
            .ok()
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(0);
        let mut children = Vec::new();
        for _ in 0..count {
            let started = tokio::task::spawn_blocking(|| {
                aura_exec_tools::priority::lowered(|| {
                    Command::new("sh")
                        .args(["-c", "while :; do :; done"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .spawn()
                })
            });
            if let Ok(Ok(Ok(child))) = started.await {
                children.push(child);
            }
        }
        Self(children)
    }

    pub(super) fn count(&self) -> usize {
        self.0.len()
    }
}

impl Drop for Burn {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn the_content_is_read_from_its_names() {
    let content = Content::named("code, mail");
    assert!(content.code && content.mail && !content.tools && !content.resize);
    assert_eq!(content.describe(), "code,mail");
    let all = Content::named("all");
    assert!(all.code && all.tools && all.mail && all.long && all.resize);
    assert_eq!(Content::named("").describe(), "prose");
}
