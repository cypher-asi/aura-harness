//! A message on its way: sent by an agent to a peer ([`send`]), then
//! given to the peer on the event loop ([`deliver`]).

use super::*;

/// Send `text` of `kind` from the agent of `circle` to `to`, about
/// `subject`, for the sender's todo `todo`, to wait in `to`'s queue or
/// not as [`super::follow_up`] decides ([`send_letter`]). Returns the
/// subject.
///
/// # Errors
/// As [`send_letter`].
#[cfg(test)]
pub(super) fn send(
    hub: &AgentHub,
    circle: &Circle,
    kind: InboxKind,
    to: &Peer,
    subject: Option<&str>,
    text: &str,
    todo: Option<&str>,
) -> Result<String, String> {
    let letter = Letter {
        subject,
        todo,
        ..Letter::new(kind, text)
    };
    send_letter(hub, circle, to, letter).map(|sent| sent.subject)
}

/// A message to send: what it is, says and is about, and how it reaches
/// a busy recipient.
#[derive(Clone, Copy)]
pub(super) struct Letter<'a> {
    pub refs: &'a [AttachmentRef],
    pub kind: InboxKind,
    pub text: &'a str,
    /// What it is about; `None` decides as [`send_letter`] says
    pub subject: Option<&'a str>,
    /// The sender's todo it is for
    pub todo: Option<&'a str>,
    /// How the sender asked it to reach a busy recipient; `None` for the
    /// default ([`super::follow_up::default_mode`])
    pub delivery: Option<DeliveryMode>,
    /// Whether it is an assignment that starts a fresh conversation
    pub fresh: bool,
    /// Whether it is an assignment that follows on from its member's
    /// earlier one, when it has one: neither fresh nor plan-only
    /// ([`super::task_start`])
    pub follows_on: bool,
}

impl<'a> Letter<'a> {
    pub(super) const fn new(kind: InboxKind, text: &'a str) -> Self {
        Self {
            kind,
            text,
            subject: None,
            todo: None,
            refs: &[],
            delivery: None,
            fresh: false,
            follows_on: false,
        }
    }
}

/// What [`send_letter`] sent: its subject, and how it reaches its
/// recipient if that is busy.
pub(super) struct Sent {
    pub id: String,
    pub subject: String,
    pub mode: DeliveryMode,
}

/// Send `letter` from the agent of `circle` to `to`: post it to the INBOX
/// tab and hand it to the event loop. Without a subject, an assignment is
/// about its text's first line, being new work; another message goes on
/// with the subject the two last wrote about, if any.
///
/// # Errors
/// What the sender is told instead when the thread has carried
/// [`THREAD_REQUESTS`] requests already, or the terminal is shutting
/// down.
pub(super) fn send_letter(
    hub: &AgentHub,
    circle: &Circle,
    to: &Peer,
    letter: Letter<'_>,
) -> Result<Sent, String> {
    let envelope = Envelope {
        kind: letter.kind,
        id: new_id(),
        from: &circle.me,
        to: &to.agent,
        question: letter.kind == InboxKind::Request
            && circle.coordinates()
            && to.relation == Relation::Member
            && to.agent.answers(),
        urgent: letter.kind == InboxKind::Request && circle.coordinates(),
    };
    let filed = envelope.file(&mut lock(&hub.inbox.state), &letter);
    let Some((sent, thread)) = filed else {
        return Err(thread_full(circle, to));
    };
    envelope.post(hub, &sent.subject, &thread, &letter)?;
    Ok(sent)
}

/// What a message is and who it goes between.
struct Envelope<'a> {
    kind: InboxKind,
    id: String,
    from: &'a Named,
    to: &'a Named,
    /// Whether it waits ahead of the recipient's other queued messages: a
    /// coordinator's request does
    urgent: bool,
    question: bool,
}

impl Envelope<'_> {
    /// Under the inbox's lock, `state`: settle what `letter` is about
    /// ([`send_letter`]) and its thread, count it against the thread when
    /// it is a request, settle how it reaches its recipient if that is busy
    /// ([`super::follow_up`]), and when the recipient answers on its own,
    /// have it owe an answer. Returns what was sent and the thread; `None`
    /// when the thread has carried [`THREAD_REQUESTS`] requests already.
    fn file(&self, state: &mut State, letter: &Letter<'_>) -> Option<(Sent, String)> {
        let pair = pair(self.from.agent_id, self.to.agent_id);
        let subject = letter
            .subject
            .map(str::trim)
            .filter(|subject| !subject.is_empty())
            .map(str::to_string)
            .or_else(|| {
                (self.kind != InboxKind::Assignment)
                    .then(|| state.subjects.get(&pair).cloned())
                    .flatten()
            })
            .unwrap_or_else(|| subject_of(letter.text));
        let thread = thread_id(self.from.agent_id, self.to.agent_id, &subject);
        if self.kind == InboxKind::Request {
            let carried = state.requests.entry(thread.clone()).or_default();
            if *carried >= THREAD_REQUESTS {
                return None;
            }
            *carried += 1;
        }
        // Only a newly filed assignment releases an explicit stop. Replaying a
        // saved notice never goes through file(), so it cannot reopen the barrier.
        if self.kind == InboxKind::Assignment {
            state.stopped.remove(&self.to.agent_id);
        }
        state.subjects.insert(pair, subject.clone());
        let mode = self.mode(state, letter, &thread);
        if self.to.answers() {
            let follows_on = letter.follows_on
                && self.kind == InboxKind::Assignment
                && super::task_start::has_task(state, self.to.agent_id);
            let mut owed = self.owed(letter, (&thread, &subject), mode);
            owed.follows_on = follows_on;
            state.owed.entry(self.to.agent_id).or_default().push(owed);
        }
        Some((
            Sent {
                id: self.id.clone(),
                subject,
                mode,
            },
            thread,
        ))
    }

    fn mode(&self, state: &mut State, letter: &Letter<'_>, thread: &str) -> DeliveryMode {
        super::follow_up::settle_mode(state, self.to.agent_id, &self.id, |owed| {
            // Steering accepts only text; file-bearing mail needs a full prompt.
            if !letter.refs.is_empty() {
                return DeliveryMode::Queue;
            }
            letter.delivery.unwrap_or_else(|| {
                if self.question && letter.text.contains(['?', '？']) {
                    return DeliveryMode::Inject;
                }
                let about = (thread, letter.todo);
                super::follow_up::default_mode(
                    owed,
                    self.from.agent_id,
                    self.kind,
                    about,
                    letter.fresh,
                )
            })
        })
    }

    /// What the recipient owes for `letter`, sent in `thread` about
    /// `subject` and reaching it by `mode`. An assignment keeps what it
    /// asked, cut short, for the member's card.
    fn owed(
        &self,
        letter: &Letter<'_>,
        (thread, subject): (&str, &str),
        mode: DeliveryMode,
    ) -> Owed {
        let brief = if self.kind == InboxKind::Assignment {
            super::brief_of(letter.text)
        } else {
            String::new()
        };
        Owed {
            id: self.id.clone(),
            kind: self.kind,
            from: self.from.agent_id,
            thread: thread.to_string(),
            subject: subject.to_string(),
            todo: letter.todo.map(str::to_string),
            withdrawn: false,
            fresh: false,
            taken: false,
            follow_up: mode != DeliveryMode::Queue,
            follows_on: false,
            pushes: Some(Vec::new()),
            brief,
        }
    }

    /// Post the message `text`, about `subject` in `thread`, to the INBOX
    /// tab and hand it to the event loop.
    ///
    /// # Errors
    /// What the sender is told when the terminal is shutting down.
    fn post(
        &self,
        hub: &AgentHub,
        subject: &str,
        thread: &str,
        letter: &Letter<'_>,
    ) -> Result<(), String> {
        let text = letter.text;
        let (kind, from, recipient) = (self.kind, self.from, self.to);
        let header = inbox::header(kind, &self.id, from.short(), &from.name, subject);
        // The sender's words follow the header the harness wrote from the
        // sender it authenticated; a line in them that opens like the
        // harness's framing is quoted, so it can't pass for another
        // sender, the harness or the user.
        let mut prompt = format!("{header}\n\n{}", inbox::quote_body(text.trim()));
        if self.question {
            prompt.push_str(&format!("\n\nIf work is ongoing, answer now before the next long tool (or state what is pending/blocked). Use send_to_agent agent_id={} subject=inbox-answer:{} once, then continue your work. Otherwise end your turn with your answer; it goes back automatically.", from.agent_id.to_hex(), self.id));
        } else if let Some(footer) = footer(kind, from, recipient.answers()) {
            prompt.push_str("\n\n");
            prompt.push_str(&footer);
        }
        hub.post_mail(mail_view(kind, thread, subject, (from, recipient), text));
        info!(
            from = %from.agent_id.to_hex(),
            to = %recipient.agent_id.to_hex(),
            ?kind,
            %subject,
            "Sending an inbox message"
        );
        let notice = Notice {
            to: recipient.agent_id,
            shown: shown(&header),
            prompt,
            inbox: Some(kind),
            topic: None,
            urgent: self.urgent,
        };
        super::saved::send_with_refs(hub, notice, letter.refs.to_vec())
            .map_err(|()| "the terminal is shutting down".to_string())
    }
}

/// What a message of `kind` from `from` ends with: how the answer gets
/// back, when the recipient `answers` on its own, else how to give one.
fn footer(kind: InboxKind, from: &Named, answers: bool) -> Option<String> {
    let from = from.short();
    match (kind, answers) {
        (InboxKind::Reply, _) => None,
        (InboxKind::Assignment, true) => Some(format!(
            "When it is done, end your turn with a short report: it goes back to {from} on its own."
        )),
        (InboxKind::Request, true) => Some(format!(
            "End your turn with your answer: it goes back to {from} on its own."
        )),
        (_, false) => Some(format!(
            "Answer {from} with `send_to_agent` if it needs an answer."
        )),
    }
}

/// What the sender is told when its thread with `to` is full.
fn thread_full(circle: &Circle, to: &Peer) -> String {
    let with = to.agent.short();
    let full = format!("Your thread with {with} has carried {THREAD_REQUESTS} messages.");
    match circle.coordinator() {
        Some(coordinator) if coordinator.agent.agent_id != to.agent.agent_id => format!(
            "{full} Stop going back and forth: take what is still open to {} in a short report.",
            coordinator.agent.short()
        ),
        _ if circle.coordinates() => {
            format!("{full} Decide it yourself, or tell the channel what is blocked.")
        }
        _ => format!("{full} Stop going back and forth and end your turn with what is still open."),
    }
}

/// The line a chat shows for a message with `header` sent into a running
/// turn, which the chat doesn't show itself.
pub(super) fn shown(header: &str) -> String {
    format!("✉ {}", header.lines().next().unwrap_or_default())
}

/// The INBOX tab's view of a message of `kind` in `thread`.
pub(super) fn mail_view(
    kind: InboxKind,
    thread: &str,
    subject: &str,
    (from, to): (&Named, &Named),
    text: &str,
) -> MailView {
    MailView {
        id: next_mail_id(),
        thread_id: thread.to_string(),
        subject: subject.to_string(),
        from_id: from.agent_id.to_hex(),
        from_name: from.full(),
        to_id: to.agent_id.to_hex(),
        to_name: to.full(),
        reply: kind == InboxKind::Reply,
        text: text.to_string(),
        sent_ms: now_ms(),
    }
}

/// `a` and `b` in one order, whichever of them writes.
fn pair(a: AgentId, b: AgentId) -> (AgentId, AgentId) {
    if a.to_hex() <= b.to_hex() {
        (a, b)
    } else {
        (b, a)
    }
}

/// The thread of `a` and `b` about `subject`, whichever of them writes.
pub(super) fn thread_id(a: AgentId, b: AgentId, subject: &str) -> String {
    let (low, high) = pair(a, b);
    let key = format!("{}:{}:{subject}", low.to_hex(), high.to_hex());
    let hash = blake3::hash(key.as_bytes()).to_hex();
    format!("inbox:{}", &hash.as_str()[..16])
}

/// A new message id, unique enough to find a message in a conversation.
pub(super) fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

/// Give the inbox message `notice` of `kind` to its agent. To a busy
/// agent, a follow-up goes into its running turn or stops it, as its
/// sender settled ([`super::follow_up`]). Otherwise an assignment is a new
/// task, and any other message starts a turn that carries on with the
/// agent's latest task; either waits in the agent's queue while it is
/// busy, an urgent one ahead of the others. A new member of a channel
/// whose agents run in the cloud first starts moving to a machine of its
/// own, and the message waits for the move.
pub(in crate::event_loop) async fn deliver(
    state: &mut LoopState<'_>,
    notice: Notice,
    kind: InboxKind,
) {
    let Notice {
        to,
        shown,
        prompt,
        urgent,
        ..
    } = notice;
    if state.hub.inbox.is_stopped(to) {
        stopped_mail(state, to, prompt, urgent, kind).await;
        return;
    }
    info!(agent = %to, %shown, "Delivering an inbox message");
    let mode = super::follow_up::take_mode(&state.hub, &prompt);
    if super::follow_up::deliver_busy(state, to, mode, &prompt, &shown).await {
        return;
    }
    let attachments = super::saved::delivered(&state.hub, to, &prompt);
    if kind == InboxKind::Assignment {
        crate::event_loop::factory::hooks::on_assignment(state, to, &prompt);
        // A member may have joined: every placed member reaches it now.
        crate::event_loop::cloud::refresh_reach(state).await;
    }
    // A member that can't have its machine fails, and its senders are
    // told: the message must not run here instead.
    if lock(&state.hub.cloud_starts).remove(&to)
        && !crate::event_loop::cloud::start_in_cloud(
            state,
            to,
            crate::event_loop::cloud::StartCause::Work,
        )
        .await
    {
        return;
    }
    super::submit(state, to, inbox_work(prompt, attachments, urgent, kind)).await;
}

/// Mail `prompt` of `kind` came for `to`, which the user stopped: a
/// coordinator that stays on keeps it ([`super::always_on::hold`]); any
/// other agent's stop lasts, and the mail is dropped.
async fn stopped_mail(
    state: &mut LoopState<'_>,
    to: AgentId,
    prompt: String,
    urgent: bool,
    kind: InboxKind,
) {
    if super::always_on::stays_on(&state.hub, to) {
        let attachments = super::saved::delivered(&state.hub, to, &prompt);
        let work = inbox_work(prompt, attachments, urgent, kind);
        super::always_on::hold(state, to, work).await;
        return;
    }
    super::saved::delivered(&state.hub, to, &prompt);
    super::take_withdrawn(&state.hub, to, &prompt);
}

/// The work of the inbox message `prompt` of `kind`: an assignment is a
/// new task, any other message carries on with the agent's latest one.
fn inbox_work(
    prompt: String,
    attachments: Vec<AttachmentRef>,
    urgent: bool,
    kind: InboxKind,
) -> Work {
    let request = if kind == InboxKind::Assignment {
        Request::New
    } else {
        Request::Resume
    };
    Work::Prompt {
        prompt: Prompt {
            attachments,
            urgent,
            ..Prompt::inbox(prompt, request)
        },
        shown: false,
    }
}
