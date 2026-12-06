# Collapsibles

Every collapsible in the desktop app, and in the terminal UI where it
shares the code, and how it opens and closes. The style guide
(`STYLEGUIDE.md`) and the design system (`docs/design-system.md`,
"Fold motion") describe the motion; this is the list of what uses it.

## The one fold motion

Every collapsible opens and closes with one motion,
`aura_ui::design::FoldMotion`: `FOLD`, 150 ms, eased out by
`fold_progress` (cubic), the same both ways. The chevron turns, and the
rows under the collapsible open or close between their neighbours while
the rows around it slide, all on the same clock. The desktop runs it in
`surface/aura-desktop/src/shell/pointer/turn.rs` (grid and hosted lists,
drawers) and `surface/aura-desktop/src/chat/fold.rs` (the native chat).
A list longer than its panel folds the same way: when both the frame
before the click and the frame after it have rows of their own under
the collapsible, as a section running to the panel's bottom has, both
are drawn, stacked. Opening, the section's rows grow in under its
header and push what came after them down out of the panel; closing,
they shrink and what comes after them rises from below. Which way the
fold goes comes from the recorded `FoldExtent` or the arrow that
flipped.
The rows a fold moves stop above the notice under the lowest right panel
(`App::notice_area`): the notice's raised border and box stay exactly
where they are while the list folds or unfolds above them.

A click that undoes a fold still running, as a second click on the same
chevron does, turns it back from where it got to: the rows and the
chevron go back on the same curve (`FoldMotion::reversed`), never
jumping, and are done within `FOLD`. The chat riding on a drawer starts
back from where it was painted too.

The desktop starts it in one of three ways, by how the collapsible is
found:

- **Recorded**: the component that draws the collapsible records it as a
  `FoldControl` (`src/app/fold_controls.rs`). A click that changes its
  `FoldExtent` starts the motion: a foldable `ListHeading`, an item with
  the fold chevron, a heading item (a project), an item with a `▸`/`▾`
  badge (a benchmark), a drawer header (`list_drawer::Header`), or the
  to-do drawer's "Finished to-dos" row. The chevron that turns is the
  one on the row the control moved to.
- **Chevron**: nothing records it, and a click flips a `▸`/`▾` (or
  Carbon's fold icons) on the row it lands on. The rows around that
  chevron move with the same motion.
- **Native chat block**: the desktop's own chat folds a block of steps,
  an inbox message (`ChatAction::ToggleGroup`) or a plan card
  (`ChatAction::TogglePlan`) with the same motion, in `chat/fold.rs`. A
  chevron the chat paints beside prose rather than in cells (an inbox
  message's, a plan card's) is drawn by `chat/chevron.rs` as the grid's
  turning chevron, so it turns the same way.

The desktop paints the chat's conversation itself, not in the grid's
rows, so a fold of a drawer under the chat (the to-do drawer, QUEUE)
does not move it with the rows. Instead the chat rides on the drawer:
its bottom edge is the drawer's top border as the fold draws it each
frame (`paint::fold::row_shift`), and the conversation moves from where
it was painted before the click to where it now rests, on the same
motion (`chat/paint/ride.rs`). A chat at its end keeps its newest
message right on the drawer the whole way.

The terminal UI draws in whole cells, so it switches at once. It shares
the code that draws and records every collapsible below; only the motion
is the desktop's. Folds done from the keyboard (`Ctrl+O`, Space, Enter,
`e`/`c`) and from a context menu's Collapse/Expand switch at once
everywhere: a menu fold would start from a frame with the menu still
painted over the rows.

## Index

"Before" says whether the collapsible animated before the fold motion
became one shared value (RUS375). "Shared" says whether the terminal UI
draws it with the same code.

| Area | Collapsible | Where (`src/` of aura-ui-terminal unless noted) | How it moves | Before | Shared |
|---|---|---|---|---|---|
| Right panel | INFO's sections | `renderer/channel_info.rs` | Recorded, heading | Yes | Yes |
| Right panel | MEMBERS' ACTIVE, ARCHIVED and archived days | `renderer/channel_side.rs`, `renderer/channel_archive.rs` | Recorded, heading | Yes | Yes |
| Right panel | MEMBERS' member with subagents | `renderer/channel_side.rs` | Recorded, chevron item | Yes | Yes |
| Right panel | QUEUE's days | `renderer/channel_queue/` | Recorded, heading | Yes | Yes |
| Right panel | TASKS' days, plans and rounds | `renderer/tasks/mod.rs` | Recorded, heading and chevron item | Yes | Yes |
| Right panel | HISTORY's days | `renderer/channel_history.rs` | Recorded, heading | Yes | Yes |
| Right panel | REPO's uncommitted changes | `renderer/repo_tab/rows.rs` | Recorded, chevron item | Yes | Yes |
| Right panel | SANDBOX's folders | `renderer/sandbox.rs` | Recorded, chevron item | Yes | Yes |
| Right panel | INBOX's thread messages (over the chat) | `renderer/inbox/mod.rs` | Chevron | Yes, untested | Yes |
| Right panel | INBOX's threads | `renderer/inbox/mod.rs` | Menu only: switches at once | No | Yes |
| Chat column | To-do drawer: fold, `+N more`, `less`, maximize | `renderer/todo_drawer/`, `renderer/list_drawer/` | Recorded, drawer | Yes | Yes |
| Chat column | To-do drawer: "Finished to-dos" | `renderer/todo_drawer/` | Recorded, drawer | **Opening only: closing a long list snapped** | Yes |
| Chat column | Queued messages panel: fold, `+N more`, `Show less` | `renderer/queue_panel/`, `renderer/list_drawer/` | Recorded, drawer | Yes | Yes |
| Chat column | The chat's lists (finished to-dos, queued, active) | `renderer/chat_panel/` | Chevron | Yes | Yes |
| Chat column | Steps, tool calls, thinking, `… more lines`, turn records (grid chat) | `renderer/chat_lines/group.rs` | Chevron | Yes | Yes |
| Chat column | Messages from other agents' inboxes | `renderer/chat_lines/inbox.rs`; desktop `chat/inbox/`, `chat/chevron.rs` | Chevron in the grid; native chat block on the desktop, its chevron turning | **Partly: the desktop's chevron snapped** | Rows and headline yes, motion desktop |
| Chat column | Plan cards | `renderer/chat_lines/plan_card.rs`; desktop `chat/plan_card/`, `chat/chevron.rs` | Native chat block on the desktop, its chevron turning | **No: snapped** | Rows yes, motion desktop |
| Chat column | Step groups, tool calls, thinking and boot consoles (desktop native chat) | `surface/aura-desktop/src/chat/fold.rs` | Native chat block | Yes | Rows yes, motion desktop |
| Chat column | The running thought under the working line: `▸ show all thinking` / `▾ hide thinking` | `renderer/chat_panel/live_tail.rs`, `app/running_thought.rs`; desktop `chat/paint/tail.rs` | Opens the turn's thoughts and their group in the conversation; native chat block on the desktop (`ChatAction::ToggleThought`) | New (RUS476) | Rows yes, motion desktop |
| Chat column | The running tool call from the working line (`Running run_command…`): opens the call's step and its group, its input, folder and output as it arrives (`No output yet.` before any) | `renderer/chat_panel/live_tail.rs`, `app/running_thought.rs`, `renderer/activity/tool.rs`; desktop `chat/paint/tail.rs` | Opens the step in the conversation, which stays open once the call ends; native chat block on the desktop (`ChatAction::ToggleRunningTool`) | New (RUS542) | Rows yes, motion desktop |
| Chat column | Another agent's message given to the running turn (`✉ COO7: … · added to the running turn`): opens to who sent it, the delivery, when it arrived and the whole body | `renderer/chat_lines/inbox.rs`, `renderer/chat_lines/doc/inbox.rs`; desktop `chat/inbox/` | As an inbox message (`UiCommand::MailSteered`, `ChatAction::ToggleGroup`) | New (RUS542) | Rows and headline yes, motion desktop |
| Chat column | LOG's run, turn and step panels | `renderer/run_log/` | Chevron | Yes, untested | Yes |
| Chat column | GRAPH's run tree | `renderer/graph.rs` | Keyboard only: switches at once | No | Yes |
| Chat column | Time tab's agents | `renderer/flow_timeline.rs` | Chevron | Yes, untested | Yes |
| Left panel | CHANNELS' groups | `renderer/agents/channels.rs` | Recorded, heading | Yes | Yes |
| Left panel | PROJECTS' projects | `renderer/agents/projects.rs` | Recorded, heading item | **No: snapped** | Yes |
| Left panel | PROJECTS' agents with spawns | `renderer/agents/projects.rs` | Recorded, chevron item | Yes | Yes |
| Left panel | ARCHIVE's days and agents | `renderer/agents/archive.rs` | Recorded, heading and chevron item | Yes | Yes |
| Left panel | BENCH's benchmarks | `renderer/agents/bench/mod.rs` | Recorded, badge | **Partly: a click on the row's second line snapped** | Yes |
| Settings, Profile, Home | Nothing folds | `renderer/shell/` | None | n/a | n/a |

## Not folds

These change size but are not an up/down fold, so they keep their own
motion or none:

- The flow canvas's cards (GRAPH): folding a card lays the 2D graph out
  again (`surface/aura-desktop/src/canvas/`).
- A panel's maximize and restore, and `/expand`: the layout switches.
- The hamburger's right-column slide: sideways, over `TAB_SWIPE`
  (150 ms, the same cubic ease-out), in `app/side_column.rs`.
- The ATTACHED strip over the input: it slides up out of the input
  box's rule as the first attachment comes and back down as the last
  goes, on `FoldMotion` (`FOLD`, the same both ways), in an agent's
  chat, a channel's and a member's. The terminal UI records it
  (`App::attached_strip`) and switches at once; the desktop slides it in
  `surface/aura-desktop/src/shell/strip_slide.rs` and
  `paint/strip_slide.rs`.

## Tests

- `aura-ui` `design.rs`: `FoldMotion` opening and closing mirror each
  other on one curve and both end at `FOLD`.
- `aura-ui-terminal` `view/tests.rs`: which list rows are recorded.
- `aura-desktop` `shell/pointer/tests/fold_samples.rs`: a project, a
  CHANNELS group, a HISTORY day, a benchmark, a LOG panel, an INBOX
  message and a Time row, each folded and opened by a click, move
  smoothly through the one motion, which runs for `FOLD` and stops.
- `aura-desktop` `shell/pointer/tests/fold_motion.rs`, `side_folds.rs`,
  `chat_folds.rs` and `chat/fold/tests.rs`: MEMBERS, INFO, the drawers,
  an agent with subagents, the chat's lists and the native chat's
  groups, inbox messages and plan cards.
- `aura-desktop` `chat/inbox/tests.rs`: a reply's chevron, drawn by
  `chat/chevron.rs`, is painted at rest, part way round on the fold
  motion a third of the way in, and pointing down at `FOLD`, on pinned
  instants; closed again mid-turn it turns back from where it was.
  `shell/pointer/tests/native_plan.rs`: a plan card's chevron folds the
  card on the same motion.
- `aura-desktop` `shell/pointer/tests/notice_folds.rs`: a notice under
  MEMBERS is painted the same before, during and after ARCHIVED opens
  and closes; `paint/fold/tests/mod.rs`: nothing moving is painted past the
  notice's top.
- `aura-desktop` `shell/pointer/tests/overflow_folds.rs`: MEMBERS' ACTIVE
  with more members than the panel shows folds and opens smoothly, after
  a member joins too, and turned back part way goes back from where it
  was; `paint/fold/tests/both_sides.rs`: a gap both frames paint rows in
  draws both, the section's and what comes after it, from the click to
  the end.
- `aura-desktop` `shell/pointer/tests/drawer_push.rs`: the native chat
  riding on the to-do drawer as it closes and opens, at its end and
  scrolled up.
- `aura-desktop` `shell/pointer/tests/history_folds.rs`: "Finished
  to-dos" closes as the mirror of opening, frame by frame, for a short
  list and a channel's long one, and a second click part way turns it
  back from where it is, rows, chevron and the chat riding on it;
  `aura-ui-terminal` `renderer/todo_drawer/tests/folds.rs`: the row is
  recorded, folded or open, wherever it moves; `aura-ui` `design.rs`: a
  fold turned back goes on from where it got to.
- `aura-desktop` `shell/pointer/tests/strip_slide.rs` and
  `paint/strip_slide_tests.rs`: the ATTACHED strip rising and sinking on
  the fold motion in an agent's chat, a channel's and a member's, turning
  round part way, and showing at once for another agent or a view over
  the chat; `aura-ui-terminal` `renderer/tests/input_overlays.rs`: where
  the strip is recorded.
