//! What a working agent is doing, for the second row of a channel member.
//!
//! The row reads it from that agent's chat: the tool call under way, as
//! its chat header names it, else that the agent is writing its reply,
//! else that it is thinking, as the model does between steps too. A
//! tool's line too wide for the row goes to the title model once the tool
//! has run for [`ASK_AFTER`], and only while the member is on screen; the
//! shorter line it writes stands in for that step's line.
//!
//! When the row moves from one step to another, or between a step and
//! the member's title or idle line, the old line leaves upward and the
//! new one comes in from below for [`SLIDE`]. Text that changes under the
//! same step (a narrower panel), a row that names no step (a start step
//! and its clock, an error) and a row seen again after it was off screen
//! just show the new text. The cells always hold the new line, so a
//! terminal just changes the words.
//!
//! A frame reads a member's line from its chat only when a command for
//! that chat may have changed it (see `memo`), so the text members stream
//! costs no reads. A working member with a task takes turns between this
//! line and its task title (see `rotation`); those turns fade rather
//! than slide, and the row remembers since when, on the frame clock, it
//! has shown the member at work.

use super::format::{format_tool_label_of, ToolArgs};
use super::App;
use crate::components::{truncate_record_info, Activity, Message, ToolStep};
use crate::events::{UiCommand, UiEvent};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

mod memo;
mod rotation;
pub(crate) use memo::changes_line;
use memo::{Memo, Stamp};
pub(crate) use rotation::{offset_of, phase, Phase, Shows, FADE_STEPS};

/// How long the old line takes to leave and the new one to arrive.
pub(crate) const SLIDE: Duration = Duration::from_millis(180);

/// How long a tool runs before its line, too wide for the row, goes to
/// the title model: most quick calls are over by then.
const ASK_AFTER: Duration = Duration::from_secs(1);

/// Steps per agent remembered as sent to the title model. Calls that run
/// side by side are each asked about once, so a few is plenty.
const ASKED_KEPT: usize = 16;

/// What the row says while the model thinks, and between steps.
const THINKING: &str = "Thinking";
/// What the row says while a reply is streaming.
const WRITING: &str = "Writing";

/// What a member's second row names. The row slides when it moves from
/// one of these to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Named {
    /// A working member's step, a tool use id or `thinking` or `writing`,
    /// and whether the line is the title model's shorter one
    Step { id: String, shortened: bool },
    /// The member's title or subtask, or that it works or is idle
    Resting,
    /// A working member's task title, its turn in the rotation (see
    /// `rotation`): the row turns to it and back without a swipe
    Title,
}

/// A member's second row: what it says and what it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MemberLine {
    pub text: String,
    /// `None` for a row that only changes in place: a start step and its
    /// clock, an error, a warning
    pub named: Option<Named>,
    /// Whether `text` is a running tool's own line, its arguments whole,
    /// that has run [`ASK_AFTER`]: the title model may shorten it
    pub can_shorten: bool,
}

impl MemberLine {
    /// A row that names no step, and so never slides.
    pub(crate) fn fixed(text: String) -> Self {
        Self {
            text,
            named: None,
            can_shorten: false,
        }
    }

    /// The member's title or idle line.
    pub(crate) fn resting(text: String) -> Self {
        Self {
            text,
            named: Some(Named::Resting),
            can_shorten: false,
        }
    }

    /// A working member's task title, in its turn.
    pub(crate) fn title(text: String) -> Self {
        Self {
            text,
            named: Some(Named::Title),
            can_shorten: false,
        }
    }

    /// Whether the line is a working member's: its step or its title.
    pub(crate) fn is_live(&self) -> bool {
        matches!(self.named, Some(Named::Step { .. } | Named::Title))
    }
}

/// The old and new text of one status line, and how far the swipe has gone.
#[derive(Debug, Clone, PartialEq)]
pub struct TextSlide {
    /// Screen row
    pub y: u16,
    /// First column of the text
    pub x: u16,
    /// Columns the text may cover
    pub width: u16,
    /// The line leaving through the top
    pub from: String,
    /// The line coming in from the bottom
    pub to: String,
    /// 0 when `from` is in place, just under 1 when `to` has arrived
    pub t: f32,
}

/// The line last drawn on one member's row, and the one sliding out.
struct Motion {
    named: Option<Named>,
    /// The line as drawn, cut to the row
    shown: String,
    leaving: Option<String>,
    started: Instant,
    /// Since when, on the frame clock, the row has shown a working
    /// member's line: what its rotation counts from
    live_since: Option<Instant>,
    /// Whether the frame being drawn, else the one before, drew the row
    drawn: bool,
}

/// A running tool's line, kept while its arguments stay the same: they
/// can run to hundreds of KB while a file's content streams in.
struct ToolLine {
    step: String,
    args: usize,
    text: String,
    complete: bool,
}

/// The member rows drawn last frame, their swipes, and their lines.
#[derive(Default)]
pub(super) struct NowState {
    /// Each drawn member's row
    motion: HashMap<String, Motion>,
    /// Each drawn member's latest steps sent to the title model, with the
    /// shorter line once it came
    asked: HashMap<String, VecDeque<(String, Option<String>)>>,
    /// Each drawn member's running tool's line
    tools: RefCell<HashMap<String, ToolLine>>,
    /// Each drawn member's line as last read from its chat
    memo: RefCell<Memo>,
    slides: Vec<TextSlide>,
    /// Lines read from a chat, for the members benchmark
    #[cfg(test)]
    computed: std::cell::Cell<usize>,
    /// Every frame reads every line, as before `memo`, for the benchmark
    #[cfg(test)]
    memo_off: bool,
}

impl NowState {
    /// The title model's line for `agent`'s step `step`, once it came.
    fn shorter(&self, agent: &str, step: &str) -> Option<&str> {
        let (_, line) = self.asked.get(agent)?.iter().find(|(id, _)| id == step)?;
        line.as_deref()
    }

    /// Whether `agent`'s step `step` went to the title model.
    fn asked(&self, agent: &str, step: &str) -> bool {
        self.asked
            .get(agent)
            .is_some_and(|steps| steps.iter().any(|(id, _)| id == step))
    }

    /// Note that `agent`'s step `step` went to the title model, with the
    /// `line` it wrote once that came.
    fn remember(&mut self, agent: &str, step: &str, line: Option<String>) {
        let steps = self.asked.entry(agent.to_string()).or_default();
        if let Some((_, kept)) = steps.iter_mut().find(|(id, _)| id == step) {
            if line.is_some() {
                *kept = line;
            }
            return;
        }
        if steps.len() == ASKED_KEPT {
            steps.pop_front();
        }
        steps.push_back((step.to_string(), line));
    }

    /// `agent`'s running `tool`'s line, the first of its chat header's,
    /// and whether its arguments are whole.
    fn tool_line(&self, agent: &str, tool: &ToolStep) -> (String, bool) {
        let mut tools = self.tools.borrow_mut();
        if let Some(kept) = tools
            .get(agent)
            .filter(|kept| kept.step == tool.id && kept.args == tool.args.len())
        {
            return (kept.text.clone(), kept.complete);
        }
        let args = ToolArgs::parse(&tool.args);
        let label = format_tool_label_of(&tool.name, &args);
        let text = match label.lines().next() {
            Some(first) if !first.is_empty() => first.to_string(),
            _ => tool.name.clone(),
        };
        tools.insert(
            agent.to_string(),
            ToolLine {
                step: tool.id.clone(),
                args: tool.args.len(),
                text: text.clone(),
                complete: args.complete,
            },
        );
        (text, args.complete)
    }

    /// Remember `shown` as `agent`'s row, naming `named`. When it moved
    /// from one step or resting line to another and `animate` is set, the
    /// old line slides out; a newer line restarts the swipe from the one
    /// that was coming in. Returns the line leaving, the one arriving and
    /// how far the swipe has gone by `now`, the frame's time, until a
    /// frame shows the new line still.
    fn advance(
        &mut self,
        agent: &str,
        named: Option<&Named>,
        shown: String,
        (animate, now): (bool, Instant),
    ) -> Option<(String, String, f32)> {
        let Some(motion) = self.motion.get_mut(agent) else {
            self.motion.insert(
                agent.to_string(),
                Motion {
                    named: named.cloned(),
                    shown,
                    leaving: None,
                    started: now,
                    live_since: None,
                    drawn: true,
                },
            );
            return None;
        };
        motion.drawn = true;
        let same = motion.named.as_ref() == named;
        // A turn to the title or back fades instead (see `rotation`).
        let swipes = |named: Option<&Named>| named.is_some_and(|named| *named != Named::Title);
        let moved_on =
            !same && swipes(named) && swipes(motion.named.as_ref()) && motion.shown != shown;
        if moved_on && animate {
            motion.leaving = Some(std::mem::replace(&mut motion.shown, shown));
            motion.started = now;
        } else {
            if !same || !animate {
                motion.leaving = None;
            }
            motion.shown = shown;
        }
        motion.named = named.cloned();
        let elapsed = now.saturating_duration_since(motion.started);
        if elapsed >= SLIDE {
            motion.leaving = None;
        }
        let leaving = motion.leaving.clone()?;
        let t = elapsed.as_secs_f32() / SLIDE.as_secs_f32();
        Some((leaving, motion.shown.clone(), t.min(0.999)))
    }

    /// Whether a row is between its old line and its new: until a frame
    /// draws the new line in place, or for twice [`SLIDE`] by `now` when
    /// none draws the row.
    fn sliding(&self, now: Instant) -> bool {
        self.motion.values().any(|motion| {
            motion.leaving.is_some() && now.saturating_duration_since(motion.started) < SLIDE * 2
        })
    }

    /// Start a frame: drop the last one's swipes, and forget the members
    /// it didn't draw.
    fn start_frame(&mut self) {
        self.slides.clear();
        self.motion
            .retain(|_, motion| std::mem::take(&mut motion.drawn));
        let motion = &self.motion;
        self.asked.retain(|agent, _| motion.contains_key(agent));
        self.tools
            .get_mut()
            .retain(|agent, _| motion.contains_key(agent));
        self.memo
            .get_mut()
            .retain(|agent| motion.contains_key(agent));
    }

    /// Note whether `agent`'s row, drawn this frame at `now`, shows a
    /// working member's line, and since when it has.
    fn note_live(&mut self, agent: &str, live: bool, now: Instant) {
        if let Some(motion) = self.motion.get_mut(agent) {
            motion.live_since = live.then(|| motion.live_since.unwrap_or(now));
        }
    }

    /// Forget `agent`'s line when `command` for its chat can change it.
    pub(super) fn heard(&mut self, agent: &str, command: &UiCommand) {
        if changes_line(command) {
            self.memo.get_mut().forget(agent);
        }
    }
}

/// The latest step still running in `messages`.
fn live_step(messages: &VecDeque<Message>) -> Option<&Activity> {
    messages
        .iter()
        .rev()
        .find_map(|message| message.activity_step().filter(|step| step.is_running()))
}

impl App {
    /// What `agent`'s second row says while it works, from its chat: the
    /// tool it runs, else that it writes, else that it thinks. `None` when
    /// no chat is held for it. Read from the chat only when it may have
    /// changed since the last frame (see `memo`).
    pub(crate) fn now_line(&self, agent: &str) -> Option<MemberLine> {
        let (messages, streaming) = self.agent_chat(agent)?;
        let stamp = Stamp {
            messages: messages.len(),
            writing: !streaming.is_empty(),
        };
        let kept = self
            .now
            .memo
            .borrow()
            .get(agent, stamp, Instant::now())
            .cloned();
        #[cfg(test)]
        let kept = kept.filter(|_| !self.now.memo_off);
        if kept.is_some() {
            return kept;
        }
        #[cfg(test)]
        self.now.computed.set(self.now.computed.get() + 1);
        let (line, until) = self.read_now_line(agent, messages, !streaming.is_empty());
        (self.now.memo.borrow_mut()).keep(agent, stamp, until, line.clone());
        Some(line)
    }

    /// [`Self::now_line`] read from `agent`'s `messages`, and when it goes
    /// stale with no command: when a running tool's line may be shortened.
    fn read_now_line(
        &self,
        agent: &str,
        messages: &VecDeque<Message>,
        writing: bool,
    ) -> (MemberLine, Option<Instant>) {
        let mut until = None;
        let (id, text, can_shorten) = match live_step(messages) {
            Some(Activity::Tool(tool)) => {
                let (text, complete) = self.now.tool_line(agent, tool);
                let ran = tool
                    .started
                    .is_none_or(|started| started.elapsed() >= ASK_AFTER);
                if complete && !ran {
                    until = tool.started.map(|started| started + ASK_AFTER);
                }
                (tool.id.as_str(), text, complete && ran)
            }
            None if writing => ("writing", WRITING.to_string(), false),
            Some(Activity::Thinking(_)) | None => ("thinking", THINKING.to_string(), false),
        };
        let shortened = self.now.shorter(agent, id);
        let line = MemberLine {
            text: shortened.map_or(text, str::to_string),
            named: Some(Named::Step {
                id: id.to_string(),
                shortened: shortened.is_some(),
            }),
            can_shorten: can_shorten && shortened.is_none(),
        };
        (line, until)
    }

    /// Note `agent`'s second row as drawn this frame, at screen row `y`
    /// from `column`, in `room` columns. When it moved on to another step,
    /// record the swipe; when it is a running tool's line cut to fit, ask
    /// the title model once for a shorter one.
    pub(crate) fn note_member_status(
        &mut self,
        agent: &str,
        line: &MemberLine,
        animate: bool,
        (y, column, room): (u16, usize, usize),
    ) {
        let shown = truncate_record_info(&line.text, room);
        if let Some(Named::Step { id, .. }) = line.named.as_ref().filter(|_| line.can_shorten) {
            if shown != line.text {
                self.ask_shorter(agent, id, &line.text);
            }
        }
        // The swipe runs on the frame's clock, as the rotation does.
        let now = self.frame_now();
        let slide = (self.now).advance(agent, line.named.as_ref(), shown, (animate, now));
        self.now.note_live(agent, line.is_live(), now);
        let Some((from, to, t)) = slide else {
            return;
        };
        self.now.slides.push(TextSlide {
            y,
            x: u16::try_from(column).unwrap_or(u16::MAX),
            width: u16::try_from(room).unwrap_or(u16::MAX),
            from,
            to,
            t,
        });
    }

    /// Send `agent`'s step `step`, whose line `text` doesn't fit its row,
    /// to the title model, unless it went already. One the event channel
    /// can't take now goes with a later frame.
    fn ask_shorter(&mut self, agent: &str, step: &str, text: &str) {
        if self.now.asked(agent, step) {
            return;
        }
        let sent = self.try_send_event(UiEvent::CondenseNow(crate::events::CondenseRequest {
            agent_id: agent.to_string(),
            step: step.to_string(),
            text: text.to_string(),
        }));
        if sent {
            self.now.remember(agent, step, None);
        }
    }

    /// Keep the title model's `line` for `agent`'s step `step`, while that
    /// tool still runs; one for a step that has ended is dropped.
    pub(super) fn set_now_line(&mut self, agent: &str, step: &str, line: &str) {
        let line = line.trim();
        let running = self.agent_chat(agent).is_some_and(|(messages, _)| {
            messages.iter().rev().any(|message| {
                message.activity_step().is_some_and(|activity| {
                    activity.is_running()
                        && matches!(activity, Activity::Tool(tool) if tool.id == step)
                })
            })
        });
        if running && !line.is_empty() {
            self.now.remember(agent, step, Some(line.to_string()));
            self.now.memo.get_mut().forget(agent);
        }
    }

    /// How long `agent`'s row has shown it at work, by the frame clock,
    /// as of the frame before: `None` for a row that didn't.
    pub(crate) fn member_worked(&self, agent: &str) -> Option<Duration> {
        let since = self.now.motion.get(agent)?.live_since?;
        Some(self.frame_now().saturating_duration_since(since))
    }

    /// Start drawing a frame: drop the last one's swipes, and forget the
    /// members it didn't draw, so one drawn again starts still.
    pub(crate) fn start_status_frame(&mut self) {
        self.now.start_frame();
    }

    /// Status lines sliding in the last frame.
    #[must_use]
    pub fn text_slides(&self) -> &[TextSlide] {
        &self.now.slides
    }

    /// Whether a member's status line is between its old text and its new.
    #[must_use]
    pub fn status_sliding(&self) -> bool {
        self.now.sliding(self.frame_now())
    }
}

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
