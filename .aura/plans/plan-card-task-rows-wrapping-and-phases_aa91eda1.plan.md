---
name: 'Plan card: task rows, wrapping and phases'
overview: Draw the open plan card's tasks with the TASKS panel's to-do mark, font and spacing, line wrapped lines up under the text instead of the marker, add space under the overview, and group the tasks under phase headers. A new optional `phase` field on plan todos carries the phase, and a "Phase N:" prefix is the fallback.
created_at: 2026-12-06T01:47:26Z
author: 0a0d5191a2f65f5be1f14d3a94360b342a63d247c93a42373c44bbea69b3f0b4
model: claude/claude-opus-5-5
machine: aura-rus527-0a0d
todos:
- id: phase-field
  content: Add optional `phase` to PlanTodo, create_plan schema/args and keep it in sync_todo_list, with tests
  status: pending
- id: share-mark
  content: Move TaskMark into aura-ui-widgets components (of_state, ALL), use it from TASKS, add Hash to TodoState
  status: pending
- id: card-phases
  content: 'Add plan_card/phases.rs: PlanCardTodo, explicit phase then Phase N prefix fallback, groups(); module doc records the choice'
  status: pending
- id: tui-rows
  content: 'Terminal card rows: phase headers and to-dos via wrapped_list_row with the shared mark on the card fill'
  status: pending
- id: desktop-body
  content: 'Desktop chat/plan_card/body.rs: shared mark via shapes, text column wrapping, list gap under overview, phase headers; ChatColors marks'
  status: pending
- id: tests
  content: Tests for grouping (explicit, prefix, flat), wrapped-line indentation, overview gap and marks
  status: pending
- id: docs-ship
  content: Docs, changelog, fmt, clippy, crate tests, file-size check, then git_ship
  status: pending
---

# Plan card: task rows, wrapping and phases

Draw the open plan card's tasks with the TASKS panel's to-do mark, font and spacing, line wrapped lines up under the text instead of the marker, add space under the overview, and group the tasks under phase headers. A new optional `phase` field on plan todos carries the phase, and a "Phase N:" prefix is the fallback.

## Todos

- [ ] Add optional `phase` to PlanTodo, create_plan schema/args and keep it in sync_todo_list, with tests
- [ ] Move TaskMark into aura-ui-widgets components (of_state, ALL), use it from TASKS, add Hash to TodoState
- [ ] Add plan_card/phases.rs: PlanCardTodo, explicit phase then Phase N prefix fallback, groups(); module doc records the choice
- [ ] Terminal card rows: phase headers and to-dos via wrapped_list_row with the shared mark on the card fill
- [ ] Desktop chat/plan_card/body.rs: shared mark via shapes, text column wrapping, list gap under overview, phase headers; ChatColors marks
- [ ] Tests for grouping (explicit, prefix, flat), wrapped-line indentation, overview gap and marks
- [ ] Docs, changelog, fmt, clippy, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop draws the "Created Plan" card in pixels in `crates/surface/aura-desktop/src/chat/plan_card/mod.rs` (`plan_body`). It lays each to-do as one rich text, `"○ " + content`, in prose size. When the text wraps, the second line starts under the circle. The overview and the first to-do are only `0.3` of a line apart. The model it draws from is `PlanCard` in `crates/ui/aura-ui-widgets/src/components/plan_card/mod.rs`. `PlanCard::of` reads the `create_plan` call's arguments, and its `todos` field is a plain `Vec<String>`. The terminal draws the same card as rows (`open_rows`), with `TODO_MARK` and every to-do cut to one row.

The TASKS panel draws a to-do as a list item (`renderer/tasks/mod.rs`). Its mark comes from the private `TaskMark` in `renderer/tasks/mark.rs`: ☐ in the icon gray for not started, ◐ for in progress and ● for done (both in the success colour), ⊘ for cancelled, and so on. The row text is `wrapped_list_row` and `wrap_name` from `components/list_row.rs`, and continuation rows start under the name, not under the icon. On the desktop that row is drawn in the sans face at the grid's font size. Each line is one cell tall, the mark is a built-in shape (`shapes::draw`) centred in the two-cell icon column, and each item gets `theme::list_item_gap` more space.

A plan's tasks are stored in the plan file's YAML frontmatter as `PlanTodo { id, content, status, assignee }` (`crates/exec/aura-exec-tools/src/plan_tools/mod.rs`). They are written by `create_plan`, whose todo schema has only `id` and `content`. Nothing about phases is stored today.

The zui question: the desktop chat is migration batch 10, the last one, and `chat/plan_card` is not on the zui allowlist. Batch 7, the lists, has just landed. So this change stays on the current chat painter and keeps its footprint small. The new desktop code uses only `shapes::draw` and `write_rich`, which the zui-only scan does not count as painting.

## Phase 1: Carry phases in the plan data

The conventional choice is an explicit field. Add `phase: Option<String>` to `PlanTodo` with `#[serde(default, skip_serializing_if = "Option::is_none")]`, so older plans still parse and render unchanged. Then:

- In `create.rs`, add `phase` to `TodoArg`, carry it through `planned_todo` (blank counts as none) and add it to the todo item schema in `create_plan_input_schema`. Its description: "The phase or group this step belongs to, such as `Phase 2: Storage`. Steps of one phase share it. Leave it out when the plan has no phases."
- `sync_todo_list` rebuilds todos from `TodoItem`s, which have no phase. It must keep each todo's phase from the plan's existing todo with the same id, so a build never drops phases.
- Add `phase: None` to the other `PlanTodo` literals (`plan_tools/tests.rs`, `aura-app` `machine_plan_progress.rs` and `factory/plan_row/tests.rs`).
- Tests: `create_plan` writes the phase to the frontmatter and a rewrite keeps it, `sync_todo_list` keeps phases, and the schema lists `phase`.

The plan dialog (`app/plan_doc`) and the generated Markdown checklist are left as they are. The frontmatter is the source of truth.

## Phase 2: Share the to-do mark

Move `TaskMark` from `aura-ui-terminal/src/renderer/tasks/mark.rs` to a public `crates/ui/aura-ui-widgets/src/components/task_mark.rs`, along with `CANCELLED_MARK` and its module doc. Re-export it from `components/mod.rs`. Its imports become `aura_ui::events::{TaskState, TodoState, TodoView}`. Then:

- Add `pub const fn of_state(state: TodoState) -> Self`. `of_todo` delegates to it.
- Add `pub const ALL: [Self; 7]`, every mark, so a front end can resolve their colours once.
- In the TASKS renderer, delete `mark.rs` and import the shared type. `mark_tests.rs` stays where it is and imports the shared type.
- Add `Hash` to `TodoState` in `crates/ui/aura-ui/src/events/views/hud.rs`. `PlanCard` derives `Hash`.
- Remove `TODO_MARK` and its re-export once nothing uses it.

## Phase 3: Group the card's tasks by phase

Add `plan_card/phases.rs`. Its module doc records the decision.

- `PlanCardTodo { content: String, phase: Option<String>, state: TodoState }` replaces the `String` in `PlanCard::todos`. `PlanCard::of` reads `content`, `phase` and `status` from each todo argument. The status is mapped from its snake_case string; reuse a parser if `aura_ui` already has one, else use a small match. Anything unknown is `Pending`. The marks therefore show the status the call gave, which for a new plan is not started.
- **Explicit mode** applies when any todo has a non-blank `phase`. Each todo's phase is its own or, when it has none, the previous todo's. Leading todos without one have no phase. Content is not touched.
- **Prefix fallback** applies otherwise. A todo whose content starts with `Phase <N>` (case-insensitive, N a number with an optional letter, such as `2` or `2a`) followed by `:`, `-`, `–`, `—` or `.` gets the phase `Phase <N>`. Its content becomes the rest, trimmed, or stays whole when nothing is left. Words like "Phased rollout" do not match. A todo without the prefix continues the previous phase. Leading todos before the first prefixed one get `Phase <N-1>` when that first number is a whole number of 2 or more, which is the screenshot's case: Phase 2 tasks followed by "Phase 3: ...". Otherwise they have no phase.
- `PlanCard::groups()` returns runs of consecutive todos with an equal phase: `Vec<TodoGroup { phase: Option<&str>, todos: &[PlanCardTodo] }>`. A plan whose todos all have no phase is one untitled group, the flat list.

The terminal's `open_rows` changes accordingly. It keeps the overview, then a blank row. Each titled group gets a header row (bold, list-primary content text); a blank row goes before every header but the first. Each to-do is drawn by the TASKS panel's own row: `wrapped_list_row(inner, 0, TaskMark::of_state(state).icon(theme), &wrap_name(inner, 0, content, end), cell, None)`. Here `cell` is `cell_style(theme, CellState::Normal, Style::default())` with `bg = Some(card_fill(theme))`, so `PlanCard::light` still lights it, and `end` matches what `TaskList::title_rows` uses for a row with no time. Each line is wrapped in the card's sides. Long tasks now wrap, up to `MAX_NAME_ROWS`, with every further row starting at the text column.

## Phase 4: Draw it on the desktop

Move the open card's body out of `chat/plan_card/mod.rs` into a new `chat/plan_card/body.rs`. Both files stay under 500 lines and the functions under 50.

- `ChatColors` (`chat/look.rs`) gains `list_primary`, from `theme.colors.list_primary`, and `marks: [[u8; 4]; 7]`, built in `of` as `TaskMark::ALL.map(|mark| ...mark.icon(theme).color...)`. A `mark(TaskMark)` lookup finds the colour by position, so state, glyph and colour are decided only in the shared type.
- The overview stays as it is. The list starts a full `space.line` under it, where it used to start `0.3` of a line under.
- Each to-do's text is laid on its own in `SANS` at `space.mono`, the grid's font size as on TASKS, with `line_height: space.cell_h` and `list_primary`. Its width is the body's width less the icon column, `(AURA_WIDTH + ICON_GAP) * cell_w`. It is written at that offset from the body's left, so every wrapped line starts where the first one's text does.
- The mark is the glyph of `TaskMark::of_state(state).icon(theme)`, drawn with `shapes::draw` in a cell beside the first line. A one-column glyph is moved half a cell on, centring it in the two-cell icon column as the grid does for `ICON_MARK`. Its colour is `colors.mark(mark)`.
- Consecutive to-dos are `theme::list_item_gap(cell_h)` apart, as TASKS items are. A titled group's header is laid in bold `SANS` at `space.mono` in `list_primary`. Half a line goes above every header but the first, and an item gap below it.
- `plan_body` returns what to draw (text layouts and marks with their places) and the bottom, as it does now. The label's shimmer range is still taken right before the label is written.

## Tests

Widgets (`plan_card/phase_tests.rs` and `plan_card/tests.rs`):

- Explicit phases group consecutive todos and a missing phase continues the previous one.
- Prefix fallback strips `Phase 3:`, and leading unprefixed todos become `Phase 2`.
- "Phased rollout" is not a phase.
- A plan with no phases is one untitled group.
- The status argument maps to the shared mark.
- Terminal rows: headers appear, the existing golden rows are updated to the new mark column, and a long to-do's continuation row starts at the first row's text column.

Desktop (`chat/plan_card/tests.rs`, or a new `body_tests.rs` if it gets long):

- A long to-do in a narrow chat has its second line's glyphs starting at the same x as its first line's text, right of its mark.
- The to-do list starts at least a line below the overview.
- A phased plan's card is taller than the same plan without phases.
- A pending to-do's mark is drawn in the icon gray and a completed one's in the success colour.

Exec-tools tests are listed in Phase 1.

## Finishing

Update the plan card section of `docs/design-system.md` and both module docs. Write `repos/aura-harness/changelog.d/embedded-plan-card-todo-style-alignment-rus527.md`. No dependencies change, so hakari is not needed. Run these from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-exec-tools -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop -p aura-app`, which includes the desktop's `zui_only` test
- `bash scripts/check_file_size.sh`

Then `git_ship`, pulling main first because RUS512's batches land often.
