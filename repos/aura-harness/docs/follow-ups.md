# Follow-ups: interrupt, inject or queue

A coordinator often writes to a member that is already working: a
correction to the brief ("keep the text tabs, only remove the repeated
headers"), a clarification, or a new piece of work. Before this change
every such message waited in the member's queue until its turn ended, so
a member could keep building the wrong thing for the rest of its turn.

Now the sender picks, per message, how it reaches a busy agent.

| Mode | What happens | Use it for |
| --- | --- | --- |
| `inject` | The message is added to the running turn at its next safe point, before its next model call. The member adjusts without losing its work. | Corrections and clarifications of the task it is on. |
| `interrupt` | The running turn stops, and the next turn starts at once on the message. | "Stop, that's the wrong direction": every further step of the current turn is waste. |
| `queue` | The message waits in the member's queue until its turn ends (a coordinator's request ahead of the rest). | Separate work that can wait. |

An agent that isn't working starts on the message at once, whatever the
mode.

## Where the mode is set

- `send_to_agent` takes `delivery` (`inject`, `interrupt` or `queue`).
- `assign` takes `delivery` too; it only matters with `to`, as a new
  member is never busy.
- Both tools' descriptions, and the coordinator's rules
  (`COORDINATOR_RULES` in `event_loop/channels/prompt.rs`), say when to
  use each mode.
- `assign`'s answer says what happened to a busy member: "added to its
  running turn at its next step", "its running turn stops and restarts on
  this", or how many entries wait ahead of it.

The type is `aura_exec_traits::DeliveryMode`, carried on `AgentMessage`.
The terminal's inbox (`event_loop/inbox/follow_up.rs`) acts on it.

## What the member's chat shows

- Inject: `✉ COO2: Footer · added to the running turn`. In the
  conversation the message opens with "Follow-up on the work you are on,
  sent while you were working:", and the chat folds it like any inbox
  message.
- A turn that could no longer take input: `✉ COO2: Footer · its turn
  couldn't take it now, so it waits for the turn to end`.
- Interrupt: `✉ COO2: Footer · stopped the running turn to run this now`,
  then the usual "Turn cancelled" line, then the next turn opening on the
  message, labelled "Your last turn was stopped so you read this
  follow-up first:".

## Leaving no partial state

- Injected text enters the conversation only through the agent loop's
  input drain, which runs between model calls and is atomic with
  cancellation. A message the model never saw (sent as the turn ended)
  runs next, at the front of the queue, as on a cloud machine
  (`cloud/steer.rs`).
- An injected message stays in the saved outbox until its turn ends
  (`inbox::saved::turn_ended`). A restart meanwhile sends it again
  instead of losing it.
- Interrupt stops the turn on the path the user's "send now" takes for
  work a running turn can't take (`delivery::stop_turn`). What the stopped turn owes waits for the next
  turn that ends well, and the software factory's flow stays where it
  was.
- A follow-up without a todo of its own gets no reply of its own when the
  same turn also answers other work from the same sender: that work's one
  report covers it (`follow_up::covered`). A follow-up with a todo still
  reports, so its todo closes.

A cloud member behaves as a local one. Inject goes through the machine's
mid-turn input (`TURN_INPUT`), and interrupt cancels the cloud turn.

## Decisions

These are the choices made for this change. Each can be revisited.

1. **The default.** When the sender leaves `delivery` out, the message is
   injected when it follows up work the recipient has started on for that
   sender, and queued otherwise. "Follows up" means the recipient owes the
   sender a request or assignment that a turn took up and the sender
   didn't take back, and the new message is in the same thread (the same
   subject) or for the same todo. `send_to_agent` without a subject
   carries on the last subject between the two agents, so a plain
   correction to a brief is injected. A message on a new subject, or an
   assignment for another todo, is queued. This follows the user's
   guidance: inject for a follow-up on the same subject or task, queue
   for anything else.
2. **Inject's safe point is the agent loop's input drain.** That drain
   runs before each model call, between tool calls and after an answer,
   so a tool call is never cut and the message lands whole.
3. **Inject falls back to queue.** When the turn no longer takes input
   (it is ending, or the cloud node doesn't take input mid-turn), the
   message is queued as before and the chat says so.
4. **Interrupt stops turns as "send now" does.** One path
   (`delivery::stop_turn`) stops turns for the user and for follow-ups, so owed reports, approvals and the factory flow behave
   the same either way.
5. **`fresh` work is always queued.** A fresh assignment starts a new
   conversation, which can't happen inside a running turn. `assign`
   refuses `fresh` together with `inject` or `interrupt`, and the default
   never injects fresh work.
6. **Injected and interrupting assignments don't restart the factory
   flow.** They join the task under way, so `on_assignment` isn't called
   for them. A queued assignment that is a new task (the member's first,
   a `fresh` one, a plan-only one) still starts with a plan. Any other
   queued assignment follows on from the member's task: it never moves a
   build under way, and its turn starts in build mode
   (`factory/follow_on.rs`; see "Work that follows on" in
   `docs/software-factory.md`).
7. **The mode doesn't travel between processes.** Hooks that leave the
   terminal (aura-node's cross-agent hook, a remote node's mail) ignore
   it. Mail a cloud member sends from its machine gets the default.
   Coordinators run on the terminal, so their choice always applies.
8. **The mode isn't saved.** It is kept by message id until the loop
   delivers the message. Mail sent again from the outbox after a restart
   is queued, which is the safe choice.
9. **Injected mail stays in the outbox until its turn ends,** so a
   restart sends it again. A message seen twice beats one lost.
10. **Follow-up replies fold.** A follow-up with no todo adds to the work
    it followed up, so the sender gets one report for both instead of a
    second message for the same turn.

## Messages and running commands

The input drain is the only place a running turn reads a message, so a
message used to wait for the tool call in front of it. A command that
prints nothing for minutes (a `sleep 590`, a poll, a long build) held a
user's "stop and commit" until it ended, and the agent looked deaf.

11. **A user's message that reaches a running turn cuts that turn's
    foreground command short.** Send Now, Enter on the empty prompt and
    Send Now on one queue row put the message into the turn
    (`delivery::steer`), then stop the commands the agent's tool calls
    run (`aura_exec_tools::interrupt_commands`). The call returns what
    the command printed so far, with an `[INTERRUPTED]` note and the
    `interrupted_by_message` metadata, and the model reads the message
    in the same step. A cloud member gets the same: the hub sends the
    message as `turn_input` with `stop_commands`, and the node stops the
    turn's commands once its agent loop has the text. The desktop app
    and the terminal share this event loop, so both behave the same.
12. **`inject` and harness notices still wait for the step** (decision
    2): a tool call is never cut for them, and a cloud turn gets them
    without `stop_commands`. `interrupt` needs nothing new; it cancels
    the turn, which ends the call at once.
13. **A message the user types still waits in the queue by default.**
    The queue panel can edit, reorder and remove it while it waits.
    Enter again, or Send Now, sends it in now, and that now also wakes
    the agent from a long command.
14. **Long waits are not capped; they are interruptible.** Builds and
    test runs take many minutes, and a cap would push agents into sleep
    loops. A foreground command stops for the user's Stop, for a user's
    message and for a cancelled turn. `run_command`'s description tells
    agents so, and to end their turn instead of sleeping while they wait
    for other agents, whose replies start their next turn: a sleeping
    coordinator also holds back its members' replies.
15. **Only commands an agent's tool call started are cut.** The user's
    own terminal lines (registered without a `tool_use_id`), background
    jobs and a foreground `task` subagent keep running: stopping a
    subagent would lose its work, and Cancel still stops everything.

## A force-sent message reaches the model at once

After the change above a force-sent message (Send Now, Enter on the
empty prompt, Send Now on one queue row) still took 7 to 10 seconds to
reach the model. Where the time went:

| Where | Wait before | After |
| --- | --- | --- |
| The model call under way (thinking, writing a reply or a tool call) | Until the call ended: the input drain only runs between calls. This was the 7 to 10 seconds, the length of a typical thinking call. | The call stops at once. |
| Opening the call (time to first token) and the backoff before a retry | Until the stream opened, or the backoff ended | Stops at once |
| A foreground `run_command` | Until it ended | Cut short (decision 11) |
| UI to event loop, event loop to the turn, hub to node (`turn_input`) | Milliseconds: channels and one websocket frame, no polling | Unchanged |
| Other tools still running (a `task` subagent, a fetch, a call waiting for approval) | Until they end | Unchanged (decision 15) |

Measured by the tests, with a model call held open: before, the model
was told the message only when the call ended (2 s in the node test,
which holds each call 2 s; never, in the app test, whose call waits for
the test); after, about 10 ms (the tests poll every 10 ms), local and
cloud alike. The tests assert under a second:
`a_force_sent_message_reaches_a_thinking_model_within_a_second` (app),
`a_user_s_input_stops_the_model_call_under_way` (node) and
`urgent_input::*` (agent loop).

16. **A user's message sent into a turn is urgent.** The app's steering
    (`Steering::send`) and the node (`turn_input` with `stop_commands`)
    send it with `AgentRunnerHandle::send_urgent_input`. The stream
    pump races urgent input against opening the stream, the retry
    backoff and every streamed event (`stream_pump::urgent_input`), and
    stops the call when it comes. Notices and other agents' follow-ups
    are not urgent and still wait for the step (decision 12).
17. **A stopped call keeps what it finished and nothing else.** Text and
    thinking blocks it closed stay in the conversation; each tool call
    it finished writing is paired with an `[INTERRUPTED] Not run`
    result (tools only start once the stream ends, so none ran); the
    block it was still writing is dropped. A call that finished nothing
    leaves no trace. The chat's streamed reply ends with "Stopped to
    read your message", and the turn's next model call reads the
    message and answers it: no nudge is needed.
18. **Tools already running are not raced.** They may have side
    effects; `run_command` is cut short by the app (decision 11), and the
    rest end as before. A turn that no longer takes input, or a message
    with attachments, still stops the turn and runs next (decision 4).

## Coordinator questions

A coordinator's text question (`?` or `？`) to a channel member defaults to
`inject` even on a new subject. Use `inject` explicitly for a status request
without a question mark, `queue` for separate work. Files still queue. The
receipt describes filing, not reading: a running command is never cut short
and a cloud tool may be invisible here. The member can send a text answer
using the `inbox-answer:<id>` subject supplied in its prompt. The hub checks
both ends and consumes only that open request before sending a reply, not
another request. A mode that forbids messaging still relies on the normal
turn-end report. Archived members are not brought back by a question.
