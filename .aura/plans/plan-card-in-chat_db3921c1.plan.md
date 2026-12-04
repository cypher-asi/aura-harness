---
name: Plan card in chat
overview: 'Stop posting the "Planning first" notice when a member''s task starts planning, and show each create_plan call as a card in the chat: "Creating plan..." shimmering while it is written, then "Created Plan" with the plan title and a chevron. Clicking the card opens the plan in a modal. This works in the terminal UI and in the desktop''s native chat.'
created_at: 2026-12-04T18:27:17Z
author: 6af79cb7627154787d282668e3e98b809ce137de85808428a824847658ea3bbb
model: claude/claude-opus-5-5
machine: aura-rus377-6af7
todos:
- id: notice
  content: Remove PLANNING_FIRST from factory hooks, skip empty plan notes, update aura-app tests and docs/software-factory.md
  status: pending
- id: component
  content: Add PlanCard component and card colour roles in aura-ui-widgets, with unit tests
  status: pending
- id: modal-close
  content: Add optional close button to components::Modal and ModalArea::close, with tests
  status: pending
- id: terminal-card
  content: Own block for plan-card steps, terminal layout with toggles, shimmer frame, hover lighting
  status: pending
- id: doc-card
  content: Element::PlanCard and ChatAction::OpenPlan in the ChatDoc, built in doc/mod.rs
  status: pending
- id: plan-modal
  content: Dialog::Plan with PlanModal state, PlanDoc::from_call, plan_lines renderer, keys, wheel, close
  status: pending
- id: desktop-card
  content: Desktop native card painting, shimmer quads, Plan spot/hit, hover fill, paint.rs split
  status: pending
- id: tests
  content: Terminal, desktop and app tests for states, transition, click-to-open and closing
  status: pending
- id: docs
  content: Record the card, roles and decisions in docs/design-system.md and add changelog entry
  status: pending
- id: ship
  content: Run fmt, clippy -D warnings, crate tests and check_file_size.sh, then git_ship
  status: pending
---

# Plan card in chat

Stop posting the "Planning first" notice when a member's task starts planning, and show each create_plan call as a card in the chat: "Creating plan..." shimmering while it is written, then "Created Plan" with the plan title and a chevron. Clicking the card opens the plan in a modal. This works in the terminal UI and in the desktop's native chat.

## Todos

- [ ] Remove PLANNING_FIRST from factory hooks, skip empty plan notes, update aura-app tests and docs/software-factory.md
- [ ] Add PlanCard component and card colour roles in aura-ui-widgets, with unit tests
- [ ] Add optional close button to components::Modal and ModalArea::close, with tests
- [ ] Own block for plan-card steps, terminal layout with toggles, shimmer frame, hover lighting
- [ ] Element::PlanCard and ChatAction::OpenPlan in the ChatDoc, built in doc/mod.rs
- [ ] Dialog::Plan with PlanModal state, PlanDoc::from_call, plan_lines renderer, keys, wheel, close
- [ ] Desktop native card painting, shimmer quads, Plan spot/hit, hover fill, paint.rs split
- [ ] Terminal, desktop and app tests for states, transition, click-to-open and closing
- [ ] Record the card, roles and decisions in docs/design-system.md and add changelog entry
- [ ] Run fmt, clippy -D warnings, crate tests and check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How it works today

When a channel member's task starts planning, `factory/hooks.rs` posts the system message `PLANNING_FIRST` to the member's chat. It does this in three places: `plan_first` (directly, or through `modes::enter_plan_mode`) and `plan_first_in_cloud`. The plan itself shows only as an ordinary `create_plan` tool step inside a group of steps. Clicking that step opens the plan file as a detail view over the chat panel, and only when the file is on this computer.

The chat has one model and two front ends. `renderer/chat_lines/` lays out blocks as terminal rows (`timeline::block_runs` decides the blocks), and `renderer/chat_lines/doc/` turns those blocks into a `ChatDoc` that the desktop paints natively (`surface/aura-desktop/src/chat/`). Modals are drawn on the grid by the shared `components::Modal` in both front ends, over the native chat, and Esc or a press outside the box dismisses them (`app/modal.rs`). A shimmer already exists: `animation::shimmer_spans` on the grid and `Motion::Shimmer` quads on the desktop.

I could not read the screenshot. The upload path is on the user's machine, not this cloud box. I worked from the written description.

## Part 1: Remove the planning notice

- Delete `PLANNING_FIRST` from `crates/surface/aura-app/src/event_loop/factory/hooks.rs`. `plan_first` and `plan_first_in_cloud` still switch the member into plan mode and send `SetMode`, but post no system message.
- In `modes.rs::announce_switch`, an empty `plan_note` posts nothing, and hooks passes `""`. `/plan` and the channel planner keep their notes.
- Update the tests that asserted the notice: `tests/typed_tasks.rs` (three places), `tests/channel_plan.rs` and `tests/approval_modes.rs`. They now assert that no such system note is sent, and keep the `PLAN_NOTE` (`/plan`) check.
- Update `docs/software-factory.md` (top-level docs, line 53), which describes the notice.

## Part 2: A plan card component

Add a new `PlanCard` component to `crates/ui/aura-ui-widgets/src/components/plan_card.rs`:

- `PlanCard { title: String, state: PlanCardState }` with `PlanCardState::{Creating, Created}`.
- `PlanCard::of(step: &ToolStep) -> Option<Self>` takes a `create_plan` step. It reads `name` from its arguments with `aura_ui::format::parse_tool_args`, which also handles arguments that are still streaming, so the title appears once it has arrived. Running maps to Creating, Success to Created. A failed or denied call returns `None` and stays an ordinary failed step.
- The labels are `CREATING_LABEL = "Creating plan..."` (the user's wording) and `CREATED_LABEL = "Created Plan"`.
- `lines(width, theme, shimmer_frame: Option<usize>, hosted_icons)` gives the terminal look: four rows inside a rounded box-drawing border (`╭─╮ │ ╰─╯`) across the full width. Row one is the label in muted, row two the title (truncated with `…`) in text color, with the chevron `IconView::Small(Icon::Submenu)` (`›` in a terminal) at the right end. All cells are filled with the card fill. A terminal cannot centre the chevron between the two rows, so it sits on the title row; the desktop centres it in pixels. While Creating and `theme.animate_spinners` is on, the label shimmers through `shimmer_spans` (muted to foreground, as the working line does).
- `PlanCard::light(line, theme)` restyles a drawn row for hover: card fill becomes the hover fill and the chevron goes to `list_primary`.

Add colour roles to `aura-ui-widgets/src/design.rs`, with unit tests:

- `card_fill` is `surface`.
- `card_hover` is `surface_hover`.
- `card_border` is `faint`.

## Part 3: The card in the terminal chat

- `timeline::block_runs` treats a message whose step is a plan card as a block of its own: it never joins a run of steps.
- `layout.rs::Layout::body` gets a branch for a lone plan-card message, which lays out `PlanCard::lines`. It adds one `ToggleRow` per row with a new `ToggleTarget::Plan(message_id)`, so hovering any row lights the whole card, and any row opens it.
- `ChatLineCache` gets a `set_frame(frame)` setter, called in `chat_panel/rows.rs` before `update`, for the shimmer frame. This avoids changing `update`'s signature, which 26 call sites use. A running card is a live block, so it is laid out again every frame as running steps are.
- `chat_panel/visible.rs::push_block` lights hovered `ToggleTarget::Plan` rows with `PlanCard::light` instead of `apply_activity_hover`.
- `app/chat_hits.rs::toggle_activity_at` handles `ToggleTarget::Plan(id)` by calling `open_plan_card(id)`.

## Part 4: The card in the desktop's native chat

- In `view/chat/mod.rs`, add `Element::PlanCard(PlanCard)` and `ChatAction::OpenPlan { block }`.
- `doc/mod.rs::build_block` builds a lone plan-card message as `BlockRole::Agent` with `[Element::PlanCard, Meta?]`.
- `app/host_chat.rs::chat_action` maps `OpenPlan` to `open_plan_card(block)`. The block id is the step message's id.
- Add a new `surface/aura-desktop/src/chat/plan_card/mod.rs` with `Cursor::plan_card`, called from `block.rs`'s element match. It paints a full-width rounded card: a `faint` outer quad with a `surface` inner quad 1 px inside. Inside are the label at a smaller prose size in `muted`, the title below at a larger regular prose size in `text`, and Carbon's chevron (`Icon::Submenu`) via `shapes::icon::icon_in`, centred vertically at the right. All colours come from `ChatColors`. While Creating, the label's glyph quads are tagged `Motion::Shimmer` (muted to text), so `paint/motion.rs` sweeps them as it does the working line. The card records a `SpotKind::Plan` spot over its rectangle.
- `hits.rs` adds `ChatHit::Plan { block }`, which lights and maps to `ChatAction::OpenPlan`. The cursor becomes a hand on its own, since every non-text hit does.
- The hover fill works like the link hover. `ChatCanvas` gets a `hovered_plan: Option<u64>` field, filled from a new `Shell::chat_plan_hover`, with the field also added in `refresh.rs` `ChatInputs` and `chat_of`. The painter then paints a `card` (surface_hover) inner quad over the hovered card's fill, under its text.
- `chat/paint.rs` is at 499 lines. Move `flash` and `underline` into a new child module `chat/paint/marks.rs`, next to the new `light_plan`, so the file stays under 500.
- `select/text.rs` gets an `Element::PlanCard(_) => {}` arm, so the card is not selectable text.

## Part 5: The plan modal

The modal is a new `Dialog::Plan` with `AppState::ShowingPlan`, in `app/modal.rs`. Its state lives in a new `app/plan_card.rs`:

- `PlanModal { message: u64, version, doc: Box<PlanDoc>, scroll: usize, close_lit: bool }`.
- `open_plan_card(id)` finds the step. It loads the saved plan file when it is a local plan inside the sandbox (the existing `tool_view::plan_file` check, made `pub(super)`), so to-do statuses are current. Otherwise it builds the document from the call's arguments with a new `PlanDoc::from_call(args)` in `app/plan_doc/call.rs`, which handles `name`, `overview`, `plan` and `todos` with their status. That fallback serves cloud agents and plans still being written.
- When the step's message version changes while the modal is open, for example when the plan finishes, the document is rebuilt.

Keys and pointer follow the help dialog and the other modals:

- Up, Down, j, k, PgUp, PgDn, Home and End scroll; any other key, Esc included, closes.
- The wheel scrolls.
- A press outside the box dismisses it through the existing `dismiss_modal` path.

There is also a close control:

- `components::Modal` gets an optional close button (`Modal::closable(lit)`). It is a small icon `Button` (`Icon::Close`) at the right end of the top border, using `button_text` at rest and `button_hover` when lit, so the desktop draws it as its icon square.
- `ModalArea` gains `close: Option<Rect>`. The two struct literals to update are in `modal/mod.rs` and `app/tests/modals.rs`.
- `modal_mouse` closes on a press on it and tracks `close_lit` as the pointer moves.

For rendering, the new `renderer/modals/plan.rs` uses a wide `Modal` titled `PLAN` with the scrollbar. Its lines come from a new `renderer/plan_doc::plan_lines(doc, width, theme)`, a thin wrapper over the existing private `layout` with empty facts and `Measure::GRID`, so the modal reads like the plan document view: title, overview, TODOS checklist, body.

Wire it up:

- `renderer/modals/mod.rs` and `keys/mod.rs::modal_key` dispatch to the new modal.
- `close_dialog` drops the plan state.
- `Dialog::ALL` and `wheel_picker` include the new dialog.
- In `app/tests/wheel_every_list/mod.rs`, `fill_dialog` opens a plan card with a long plan.

## Tests

- `aura-ui-widgets`: the card's lines in both states (labels, title, chevron, border, fill), title truncation, `light`, the shimmer only while Creating, the new design roles, and the modal close button's place and `ModalArea::close`.
- `aura-ui-terminal`, in new files `renderer/tests/plan_card.rs` and `app/tests/plan_card.rs`, with `mod` lines added:
  - A running `create_plan` (ShowTool, then UpdateToolArgs) draws "Creating plan..." and the title, with no `create_plan` step header.
  - CompleteTool switches it to "Created Plan" in the same block, which is the transition.
  - The plan card stays its own block next to other steps.
  - The hosted `ChatDoc` holds `Element::PlanCard` in both states.
  - A click on a card row opens `Dialog::Plan` showing the title and body. So does `chat_action(OpenPlan)`.
  - Esc, a press outside the box and a press on the close button each close the modal.
  - Hovering lights the card.
  - The plan comes from the call when there is no file.
- `aura-desktop`, in new files `chat/plan_card/tests.rs` and `shell/pointer/tests/native_plan.rs`:
  - The card paints rounded quads inside the body, with a `Plan` spot.
  - The label's quads carry `Motion::Shimmer` only while Creating.
  - Hovering adds the hover fill, and the cursor is `Pointer`.
  - A click opens the modal (`AppState::ShowingPlan`), and Esc closes it.
- `aura-app`: the updated factory tests assert that no planning note is posted.

## Docs and shipping

- In `repos/aura-harness/docs/design-system.md`, add `PlanCard` under Components, the three colour roles under Tokens, the modal close button, and Decisions entries: the card replaces the `create_plan` step; the terminal's nearest equivalents (box border, chevron on the title row, cell shimmer, grid modal); the modal content comes from the saved file when local, else from the call; and the label keeps the user's "Creating plan..." wording.
- Add a changelog entry at `repos/aura-harness/changelog.d/<branch-last-part>.md`.
- Work on the branch from `git_start_task` ("plan card in chat").
- From `repos/aura-harness`, run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop -p aura-app`, and `bash scripts/check_file_size.sh`. Then call `git_ship`.

## Staying clear of other members

RUS373 is working on the footer, input and Dropdown, RUS375 on collapse animations (`chat/fold*`, `paint/fold*`), and RUS376 on the side panel tab row. This work does not touch the fold, input, footer or side-panel files. It shares `chat/paint.rs` (the split above) and `refresh.rs` (one field), and the merge queue handles any overlap there.
