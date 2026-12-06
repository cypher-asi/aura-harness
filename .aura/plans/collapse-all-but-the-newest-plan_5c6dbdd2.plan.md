---
name: Collapse all but the newest plan
overview: Give the chat's plan cards an open state that shows the plan's overview and to-dos inside the card. Only the newest card in a chat starts open, older ones start folded, and a fold or unfold the user makes by hand is kept.
created_at: 2026-12-05T00:49:22Z
author: 13a70657c2656f532d093c4104936b84e795cd7f40a3200c41a075821ad2a07a
model: claude/claude-opus-5-5
machine: aura-rus410-13a7
todos:
- id: widget
  content: 'PlanCard: overview, to-dos, open state, open rows, FOLD_COLUMNS, widget tests'
  status: pending
- id: rule
  content: 'Terminal: newest-plan rule, plan_open state per agent view, revision, doc open flag'
  status: pending
- id: actions
  content: 'Terminal: ChatAction::TogglePlan, App::toggle_plan_card, grid chevron click'
  status: pending
- id: term-tests
  content: 'Terminal tests in app/tests/plan_folds.rs: agent, channel and member chats, user choice kept'
  status: pending
- id: desktop
  content: 'Desktop: paint open card body, chevron spot PlanFold, hit and hover wiring'
  status: pending
- id: desktop-tests
  content: 'Desktop tests: card paint/hits and native_plan fold click'
  status: pending
- id: ship
  content: Changelog fragment, fmt, clippy, tests, file-size check, git_ship
  status: pending
---

# Collapse all but the newest plan

Give the chat's plan cards an open state that shows the plan's overview and to-dos inside the card. Only the newest card in a chat starts open, older ones start folded, and a fold or unfold the user makes by hand is kept.

## Todos

- [ ] PlanCard: overview, to-dos, open state, open rows, FOLD_COLUMNS, widget tests
- [ ] Terminal: newest-plan rule, plan_open state per agent view, revision, doc open flag
- [ ] Terminal: ChatAction::TogglePlan, App::toggle_plan_card, grid chevron click
- [ ] Terminal tests in app/tests/plan_folds.rs: agent, channel and member chats, user choice kept
- [ ] Desktop: paint open card body, chevron spot PlanFold, hit and hover wiring
- [ ] Desktop tests: card paint/hits and native_plan fold click
- [ ] Changelog fragment, fmt, clippy, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## What a plan is in chat today

The chat calls one thing a plan: the **plan card** a `create_plan` call shows as (`PlanCard` in `crates/ui/aura-ui-widgets/src/components/plan_card/mod.rs`). It holds a label ("Creating plan..." or "Created Plan"), the plan's title and a right-pointing chevron. A click anywhere on it opens the plan dialog (`ToggleTarget::Plan` in the grid, `SpotKind::Plan` / `ChatAction::OpenPlan` in the desktop's native chat). The card has no open or folded state at all, so there is nothing to collapse yet. That is posted in the channel as a finding.

Both chat views COO2 named go through one pipeline. The channel chat is the coordinator's chat with the channel's posts interleaved, and a member's chat panel is the same `App` with that member's agent view swapped in (`agent_views.rs`, `swap_chat`). Both are laid out by `ChatLineCache::update` (`renderer/chat_lines/mod.rs`), turned into a `ChatDoc` by `DocBuilder` (`renderer/chat_lines/doc/mod.rs`) and painted natively by `aura-desktop/src/chat/plan_card/mod.rs`. One rule in the cache covers both views.

## Decisions

- **What an open card shows.** Under the title, inside the card: the plan's overview, then its to-dos one per row with a "○" mark. The full plan stays one click away in the dialog. Showing the whole plan body inline would make the chat very long, and the overview plus to-dos is what a plan is at a glance.
- **How it folds.** The chevron folds and unfolds the card: it points right when folded (`Icon::Submenu`, as today) and down when open (`Icon::FoldOpen`). A click anywhere else on the card still opens the plan dialog, so the existing behaviour and tests keep working.
  - On the desktop, the chevron gets its own spot (`SpotKind::PlanFold`): a square around the chevron the height of the card's label and title. It is pushed before the card's `SpotKind::Plan` spot so `hit_in` finds it first.
  - In the grid, a click on the card's last `PlanCard::FOLD_COLUMNS` columns (its chevron, the blank by it and the border) folds it. Every other cell opens the plan.
- **The default.** A card is open when it is the newest plan card in that chat, unless the user chose otherwise. The user's choices are kept by the `create_plan` message's id in `ChatView::plan_open: HashMap<u64, bool>`, which is swapped per agent view as `group_open` is. When a new plan arrives, the one before it is no longer the newest, so it folds by itself unless the user set it by hand. Ctrl+O (expand all activity) leaves plan cards alone.

## The widget: `aura-ui-widgets`

- Add `overview: String`, `todos: Vec<String>` and `open: bool` to `PlanCard`. `PlanCard::of` reads `overview` and `todos[].content` from the call's arguments, whole or still streaming, as it reads `name`, with `open` false.
- `lines()` keeps the folded card at `PLAN_CARD_ROWS` rows. When open it adds a blank row, the overview wrapped with `info::text::wrap`, and one row per to-do cut to the width with `truncate_line`, all on `card_fill` between the side borders. The title row ends in the open or folded chevron. Add `pub const FOLD_COLUMNS: usize = 4`.
- Tests in `plan_card/tests.rs` cover reading the overview and to-dos, a folded card's 4 rows and right chevron, and an open card's rows, down chevron and equal widths.

## The fold rule and the grid: `aura-ui-terminal`

- In `renderer/chat_lines/plan_card.rs`, add `newest_plan_card(messages) -> Option<u64>` (the last message `plan_card` accepts) and `plan_card_open(chosen, newest, id) -> bool`, which returns `chosen.get(&id).copied().unwrap_or(newest == Some(id))`. This is the only place the rule lives.
- `GroupState` gains `plans: &HashMap<u64, bool>`, filled from `self.chat.plan_open` in `view_state.rs`. The test sites that build a `GroupState` get an empty map.
- `ChatLineCache::update` works out the newest card from `shown` once. `Stale::of` takes the block's `plan_open: Option<bool>` (`Some` only for a lone plan card) and hashes it into the revision, so a card is laid out again when it stops being the newest or the user folds it.
- `card_lines` and `Layout::body` set `card.open` before laying the card out. `BlockLines` keeps `plan_open`, `BlockSource` carries it in `doc/source.rs`, and `build_block` emits `Element::PlanCard` with `open` set. The `BlockSource` test constructors get `plan_open: false`.
- Add `ChatAction::TogglePlan { block }` in `view/chat/mod.rs`. Add `App::toggle_plan_card(id) -> bool`, which flips the shown state into `plan_open` and returns false for anything that is not a plan card. `chat_action` routes `TogglePlan` to it.
- In `chat_hits.rs`, `ToggleTarget::Plan(id)` folds the card when the click's column is within `FOLD_COLUMNS` of the chat text's right edge, and opens the plan otherwise. While building, check that the cards are laid out as wide as `areas.chat_text` (`rows.rs` passes the width).
- Add `plan_open` to `AgentView`, reset it as `group_open` is, and swap it in `swap_chat`.

Tests go in a new `app/tests/plan_folds.rs`, with `mod plan_folds;` in `app/tests/mod.rs` and a `show_plan_as(app, tool_id, args)` helper:

- With two plans in an agent's chat, only the newest card is open: the hosted doc's `Element::PlanCard.open` flags and the drawn text, where only the newest plan's to-dos show.
- When a third plan arrives, the second folds.
- A user's own choice is kept: an older card the user opened stays open and a newest card the user folded stays folded, across a new plan and a redraw.
- In the channel chat (`app_in_channel("co")` with posts interleaved), only the newest card is open.
- In a member's chat (`open_channel_member(1)`), only the newest card is open, and its choices survive switching to the coordinator and back.
- A grid click on the chevron columns folds the card, and a click on its title still opens the dialog. The existing `plan_card.rs` tests must still pass.

## The native chat: `aura-desktop`

- `chat/plan_card/mod.rs`: when `card.open`, lay the overview (part 2) and each to-do with its "○" mark (parts 3 and up) under the title at prose size, inside the card's fill, and grow the card to fit. The chevron is centred on the label and title block in both states, so a folded card looks exactly as it does today. Use `Icon::FoldOpen` when open. Push the `SpotKind::PlanFold` spot over the chevron before the `SpotKind::Plan` spot.
- `chat/hits.rs`: add `SpotKind::PlanFold` and `ChatHit::PlanFold { block }`, whose action is `ChatAction::TogglePlan`.
- `shell/pointer/chat.rs`: the hovered plan includes `PlanFold`, so the pointer on the chevron lights the card and shows a hand.
- Tests:
  - `chat/plan_card/tests.rs`: an open card is taller than a folded one, and its chevron spot comes before the card spot. `hit_in` on the chevron gives `PlanFold`, and elsewhere it gives `Plan`.
  - `shell/pointer/tests/native_plan.rs`: with two plans the older card is folded, a click on its chevron opens it, and a click on its body still opens the dialog.

Keep every file under 500 lines and every function under 50.

## Finishing

Add `repos/aura-harness/changelog.d/<branch tail>.md`. Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, the tests for `aura-ui-widgets`, `aura-ui-terminal` and `aura-desktop`, and `scripts/check_file_size.sh`, all from `repos/aura-harness`. Then `git_ship`.

## What could go wrong

- RUS405 is changing the chat view's spacing and scrolling, which could touch `chat_lines` or the desktop chat painter. Keep these edits to plan-card code. If the merge queue reports a conflict, pull and resolve.
- `chat_lines/mod.rs` is at 464 lines, so the helpers go in `chat_lines/plan_card.rs` to stay under 500.
