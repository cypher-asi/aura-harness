---
name: 'Agent status line: cheap updates and title/info rotation'
overview: 'Make the second line under each channel member cost little with 20+ agents working: change detection per member, no per-frame clone of the channel, and one lookup per frame. Rotate a working member''s line between its task title and its live info using a staggered fade that is drawn only on frames that already happen.'
created_at: 2026-12-03T07:17:37Z
author: bf0344fd0a4fcd7651457697c58c7e2cd9d0a2b376312a48b0a72cdeb30cf98a
model: claude/claude-opus-5-5
machine: aura-rus280-bf03
todos:
- id: start
  content: git_start_task; fetch main and check for landed RUS277/RUS278 row/animation work
  status: pending
- id: bench
  content: Add members_timings benches (terminal renderer/members_bench.rs, desktop shell/bench/members.rs) and record baseline numbers
  status: pending
- id: rotation
  content: Add app/now_line/rotation.rs (offset_of, phase, fade levels) with table-driven tests
  status: pending
- id: memo
  content: Add per-member memo with revision stamps in NowState; bump in process_agent_command/process_command/set_now_line/shed; tests
  status: pending
- id: panel
  content: 'Restructure render_channel_members: no ChannelSummary clone, active member once per frame, notes applied after'
  status: pending
- id: wire
  content: 'Wire rotation into member_status/member_item: Named::Title (no swipe), fade_color in aura-ui-widgets'
  status: pending
- id: offscreen
  content: Use remove_entry in process_offscreen_command to avoid a String per event
  status: pending
- id: member-tests
  content: 'Channel member tests: rotation, no-task, idle, no slide on flip, fade colour, no idle wakeups'
  status: pending
- id: measure-docs
  content: Re-run benches; write docs/performance.md section, module docs and changelog fragment
  status: pending
- id: ship
  content: fmt, clippy -D warnings, check_file_size.sh, crate tests; git_ship
  status: pending
---

# Agent status line: cheap updates and title/info rotation

Make the second line under each channel member cost little with 20+ agents working: change detection per member, no per-frame clone of the channel, and one lookup per frame. Rotate a working member's line between its task title and its live info using a staggered fade that is drawn only on frames that already happen.

## Todos

- [ ] git_start_task; fetch main and check for landed RUS277/RUS278 row/animation work
- [ ] Add members_timings benches (terminal renderer/members_bench.rs, desktop shell/bench/members.rs) and record baseline numbers
- [ ] Add app/now_line/rotation.rs (offset_of, phase, fade levels) with table-driven tests
- [ ] Add per-member memo with revision stamps in NowState; bump in process_agent_command/process_command/set_now_line/shed; tests
- [ ] Restructure render_channel_members: no ChannelSummary clone, active member once per frame, notes applied after
- [ ] Wire rotation into member_status/member_item: Named::Title (no swipe), fade_color in aura-ui-widgets
- [ ] Use remove_entry in process_offscreen_command to avoid a String per event
- [ ] Channel member tests: rotation, no-task, idle, no slide on flip, fade colour, no idle wakeups
- [ ] Re-run benches; write docs/performance.md section, module docs and changelog fragment
- [ ] fmt, clippy -D warnings, check_file_size.sh, crate tests; git_ship

<!-- end of generated header: edit below -->

## How the line works today

The only agent list with a live description line is a channel's MEMBERS tab in the right column (`crates/ui/aura-ui-terminal/src/renderer/channel_side.rs`). Archived members, the PROJECTS, ARCHIVE and AGENTS tabs, and the Kernel MEMBERS tab either show only a title or have no second line. The desktop draws the same `App` through `aura-desktop`, so a fix in `aura-ui-terminal` covers both the desktop and the terminal.

The line is computed on demand, not pushed:

- **Feed.** Each agent's stream reaches the UI as `UiCommand::ForAgent`. An off-screen member's command is applied to its held chat by `process_offscreen_command` (`app/agent_views/offscreen.rs`). That function swaps the chat in and out and puts back the redraw flag, so no member event asks for a frame on its own. A cloud member sends text about every 20 ms and a tool step every 25 texts.
- **Redraw.** While any member works, its spinner keeps `spinners_turning()` true. Every 50 ms tick then sets `redraw`, and the whole UI is rendered again (`redraw.rs::advance_animation`). On the desktop, the 25 ms steps between ticks only retouch quads, unless `cells_move()` is true. A status swipe (`status_sliding`) makes it true, which turns those in-between steps into full renders.
- **Per frame and per visible member.** `render_channel_members` clones the whole `ChannelSummary`, with every member and archived member, each frame. `member_item` looks for the active member with an O(N) `position` scan on every row. `now_line` walks back through up to `MAX_MESSAGES` (2,000) messages to find a running step, and while a member is thinking or writing it walks all of them. Each row also allocates its text, the truncated text and the clones in `NowState::advance`. Off-screen rows are already skipped, and the desktop already repaints only the rows whose hash changed.

So the cost grows with members × history × 20 to 40 frames a second, even when no line changed.

## Phase 1: Measure first

Before changing any behaviour, add two ignored benchmarks named `*timings` so the existing commands in `docs/development.md` pick them up.

- `crates/ui/aura-ui-terminal/src/renderer/members_bench.rs` (`#[cfg(test)] mod members_bench;` in `renderer/mod.rs`). It opens a channel with N working members (default 24 and 48, overridable with `AURA_MEMBERS_AGENTS`), most of them titled, each holding a 600-message history through `ForAgent(LoadConversation)`. The coordinator is on screen. Each simulated 50 ms tick sends every member streamed text, plus a tool start or finish every 8 ticks. It reports:
  - apply time p50 and p99;
  - whole-frame time p50 and p99 on a 200×60 `TestBackend`;
  - the MEMBERS panel alone, drawn with `render_channel_members`;
  - status lines computed per frame;
  - MEMBERS rows changed per frame;
  - how many ticks had `cells_move()` true over a 10 s window;
  - redraws requested by an all-idle titled channel over 100 ticks.
- `crates/surface/aura-desktop/src/shell/bench/members.rs` (`members_timings`). It sets up the same channel with 24 members in the window and simulates 10 s through `shell.advance` and `shell.frame`. It counts full renders against retouches and reports frame p50 and p99 and rows painted anew (`painter.built()`).

Run both in release on the unchanged code and keep the numbers as the "before".

## Phase 2: Change detection and cheaper frames

- **Memoised info per member.** Split helpers out of `app/now_line.rs` so it stays under 500 lines: a new `app/now_line/memo.rs` and a new `app/now_line/rotation.rs`. `NowState` gets two new fields:
  - a revision per agent, bumped by `process_agent_command` for every command except `AppendText`, and also by `set_now_line` and by the shed path;
  - a global counter, bumped by `process_command`, that stands for the chat on screen.
- **The memo stamp.** It is an `enum { Active(global), Held(rev) }`, plus the message count, whether the reply stream is empty, and an expiry at the tool's `ASK_AFTER` while `can_shorten` still depends on time. `now_line` returns the memoised `MemberLine` when the stamp matches. Streamed text then costs no rescan, and many events between frames collapse into at most one recompute per member per frame. The memo lives in a `RefCell`, as `tools` already does, and `start_frame` prunes it to the members drawn.
- **No channel clone.** Restructure `render_channel_members` and `rows_on_screen`:
  1. Do the mutable steps first: the rows area and scroll sync.
  2. Borrow the open channel from `&App` to build the rows and a `Vec` of `MemberNote`.
  3. Drop the borrow, then apply `note_member_status` for each note.
- **The active member once per frame.** Compute which shown member is lit once and pass it into `member_item`, instead of `members.iter().position` on every row.
- **A cheaper off-screen apply.** `process_offscreen_command` uses `HashMap::remove_entry` and puts the same key back, so each event no longer allocates a new `String`.

Keep a change only if the Phase 1 numbers show it helps.

## Phase 3: Title and info rotation

The rotation applies only to a working member whose line would show its live step (`live_line`) and that has a task title, meaning `title`, else `subtitle`, trimmed and not empty. Every other case stays as today:

- With no title, the line shows the info only.
- An idle member shows its title, else `Idle`.
- Failed, starting, waiting, reconnecting, start-step, warning and node-update lines stay fixed, because the user has to see them.

`rotation.rs` holds pure functions with no state:

- `offset_of(agent_id)` is a small FNV-1a hash into 8 slots of 250 ms, so rows flip in a loose wave across 2 s rather than all at once.
- `phase(worked, offset)` takes `worked`, the time since the member's turn started (`processing_since`, from the held view or from `ticks` for the chat on screen). It returns whether the title or the info shows, and the fade progress.
- A turn starts on its info. The first flip comes at 6 s plus the offset. After that the cycle is 6 s of info and 3 s of title.
- Each flip fades the new text in from the background to `muted` over 400 ms in 4 steps. The first info of a turn does not fade.

The transition is a colour fade, not the existing swipe, on purpose. A fade changes only cell colours, so it never sets `status_sliding` or `cells_move`. It costs no frame of its own: each step shows on the 50 ms ticks that the member's spinner already draws. With 4 levels, a row's cells change at most 4 times per flip. A step change during the title phase changes nothing on screen, which also removes some swipes.

`Named` gets a `Title` variant. `NowState::advance` never swipes into or out of `Title`, and step-to-step swipes keep their 180 ms `SLIDE`. The rotation reads the frame clock (`tab_swipes.clock` when the desktop sets it, else `Instant::now()`), so the desktop benchmark stays deterministic.

The colour comes from a new `pub fn fade_color(color, progress, theme)` in `aura-ui-widgets/src/animation/fade.rs`, built on the existing `mix` and `rgb`. If RUS277's shared animation or row pieces have landed on main by build time, use their fade or transition helper instead and adapt `member_item` to their row type.

## Tests

- `rotation.rs` has table-driven tests for `phase`:
  - info before the first flip;
  - the title at 6 s plus the offset;
  - info again after the cycle;
  - fade levels at 0, 100, 200, 300 and 400 ms after a flip;
  - no fade on a turn's first info;
  - offsets stay within 2 s, are the same each run, and spread distinct ids over more than one slot.
- `app/now_line/tests.rs` covers change detection:
  - one compute across unchanged frames;
  - a recompute after a command for that member, but not after one for another member;
  - no recompute for `AppendText` once writing, but one when streaming starts;
  - a recompute once `ASK_AFTER` passes;
  - a recompute after a switch of the chat on screen.
- `renderer/tests/channel_members.rs` (split into `channel_members/` if it would pass 500 lines) adds:
  - a titled working member that shows its step first, then its title after aging its turn with a new `cfg(test)` helper like `age_tools`, then its step again;
  - a working member with no title that always shows its step;
  - an idle titled member that always shows its title, and an idle untitled one that shows `Idle`;
  - a flip that makes no `TextSlide` and leaves `status_sliding()` false;
  - a row whose colour is between the background and `muted` during a fade and `muted` after it;
  - an all-idle channel where ticks request no redraw.
- The existing slide and title-model tests must still pass unchanged.

## Docs, changelog and shipping

- Add a "Channel members' status lines" section to `docs/performance.md`. It covers how the line is fed and redrawn, the before and after numbers from both benchmarks, and the rotation decisions: 6 s info, 3 s title, 8 × 250 ms stagger, a 400 ms 4-step fade, and no frames of its own.
- Update the module docs of `channel_side.rs` and `now_line.rs`.
- Add a changelog fragment in `repos/aura-harness/changelog.d/<branch suffix>.md`.
- From `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, and `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`. Then call `git_ship`.

## Decisions

- **Scope.** The rotation applies to channel MEMBERS, the only list with a live line. Archived members already show their title, which is the idle case.
- **Timing.** 6 s of info, then 3 s of title. The info shows first and longest because it changes; the title is the reminder.
- **Transition.** A 400 ms colour fade in 4 steps, rather than a swipe, so the rotation wakes no frames and does not turn the desktop's quad retouches into full renders.
- **Stagger.** A stable per-agent offset from 8 slots of 250 ms, anchored to each member's turn start, so rows flip in a loose wave and not in step.
- **Fixed lines** (errors, cloud start, waiting, warnings) do not rotate.

## What could go wrong

- A command path that changes a chat without passing through `process_command` or `process_agent_command` would leave a memo stale. The stamp also checks the message count, and the shed path bumps the revision on its own.
- RUS277 or RUS278 may land changes to `ListItem`, `SecondRow` or the side-panel bodies. Fetch main before building and again before shipping, and merge their changes in.
