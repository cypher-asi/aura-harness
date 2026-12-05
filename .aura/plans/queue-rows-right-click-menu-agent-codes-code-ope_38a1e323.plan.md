---
name: 'QUEUE rows: right-click menu, agent codes, code opens agent'
overview: Take the hover action buttons off QUEUE's entry rows and put them, with Open agent and Open PR page, in the app's single right-click context menu. The top-right owner shows the agent's code (RUS376) as the chat's agent link, which opens the agent in the main panel. The desktop and the terminal share the same App, so both get the change.
created_at: 2026-12-04T19:05:37Z
author: 76495d0ac653fe6efd304df1c134128c8ee3b163c134a6d67b4a76c0115c0b31
model: claude/claude-opus-5-5
machine: aura-rus387-7649
todos:
- id: start
  content: git_start_task for the queue row menu work
  status: pending
- id: menu
  content: Add MenuTarget::Merge, MenuItem::QueueAction, queue_menu.rs and wire lists.rs/open.rs
  status: pending
- id: lit
  content: Keep the entry lit while its menu is open (list.rs entry_state)
  status: pending
- id: rows
  content: Drop hover buttons from rows.rs; remove settle_queue_hover, pointer, EntryAction::short
  status: pending
- id: codes
  content: agents.rs QueueAgent with code; rows.rs and detail.rs show the code
  status: pending
- id: tests-term
  content: Rewrite channel_queue_actions.rs and extend channel_queue_agents.rs
  status: pending
- id: tests-desk
  content: Add desktop pointer test queue_menu.rs
  status: pending
- id: docs
  content: Update design-system.md, STYLEGUIDE.md, add changelog fragment
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# QUEUE rows: right-click menu, agent codes, code opens agent

Take the hover action buttons off QUEUE's entry rows and put them, with Open agent and Open PR page, in the app's single right-click context menu. The top-right owner shows the agent's code (RUS376) as the chat's agent link, which opens the agent in the main panel. The desktop and the terminal share the same App, so both get the change.

## Todos

- [ ] git_start_task for the queue row menu work
- [ ] Add MenuTarget::Merge, MenuItem::QueueAction, queue_menu.rs and wire lists.rs/open.rs
- [ ] Keep the entry lit while its menu is open (list.rs entry_state)
- [ ] Drop hover buttons from rows.rs; remove settle_queue_hover, pointer, EntryAction::short
- [ ] agents.rs QueueAgent with code; rows.rs and detail.rs show the code
- [ ] Rewrite channel_queue_actions.rs and extend channel_queue_agents.rs
- [ ] Add desktop pointer test queue_menu.rs
- [ ] Update design-system.md, STYLEGUIDE.md, add changelog fragment
- [ ] fmt, clippy -D warnings, tests, check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The QUEUE list is drawn by the terminal renderer (`crates/ui/aura-ui-terminal/src/renderer/channel_queue/rows.rs`). The desktop paints the same rows from the hosted pane views and forwards right clicks to the same `App`, so one change covers both front ends. While an entry is lit, `fitting_end` puts the entry's `entry_actions` (`run next`, `cancel`, `requeue`, `let run`) in front of the agent's label as Small `Button`s. On a narrow side panel the buttons push the label out, which is the overlay in the user's screenshot. `settle_queue_hover` in `app/apps/channels/queue.rs` is there only so a button that appears under a still pointer takes the hover.

The owner text is `MergeEntryView::agent`, which the hub fills from `origin.agent_name`. For local agents that is the name (`rust-engineer #376`); for others it is a code. `renderer/channel_queue/agents.rs::targets` maps each label to an agent id through `App::agent_link_target`. When the label resolves, the row already draws it with `design::agent_link_style`, and a click already goes `follow_queue_link` → `open_agent_link` → `open_assigned_agent`. That is the same path chat codes and TASKS rows use. So item 3 works already; it only needs to show the code.

Every right-click menu is the one `ContextMenu` in `app/context_menu/`. Side panel rows plug into it through `lists.rs::side_row_menu` with a `*_menu_at` per tab (PROCESSES is the model: `processes/mod.rs::process_menu_at` and `run_process_item`). Renderers keep the row lit while its menu is open (`renderer/processes.rs` checks `MenuTarget::Process`).

## Phase 1: Right-click menu on an entry

- Add `MenuTarget::Merge(String)` (the entry id, so the list can change under the menu) and `MenuItem::QueueAction(EntryAction)` to `app/context_menu/mod.rs`, and update the module docs. `EntryAction` is already `Copy + Eq`.
- In `open.rs::menu_label`, a `QueueAction` reads its `label` ("Run next", "Cancel", "Queue again", "Let it run"), the same words as the detail's buttons.
- Add a new file `app/apps/channels/queue_menu.rs`, registered in `channels/mod.rs`:
  - `queue_menu_at(column, row) -> Option<RowMenu>` finds the entry with `channel_queue_row_at` (day headings get no menu) and highlights it with `select_channel_queue`.
  - Its items are `entry_actions(entry)` as `QueueAction`s, then `OpenAgent` when `agent_link_target` resolves the label, then `OpenPage` when the entry has a PR.
  - `run_merge_item(item, id)` sends the action with `send_queue_action(action, Some(id))`, opens the agent with `open_agent_link`, or opens the PR with `open_link`.
  - `queue_menu_entry()` returns the id of the entry an open menu is on.
- In `lists.rs`, wire `SidePanelTab::ChannelQueue => self.queue_menu_at(..)` into `side_row_menu`, and `(MenuTarget::Merge(id), _) => self.run_merge_item(item, &id)` into `run_list_item`.
- In `queue.rs`, make `send_queue_action` and `select_channel_queue` `pub(super)`.
- In `renderer/channel_queue/list.rs::entry_state`, keep the entry lit while its menu is open (`queue_menu_entry() == Some(entry.id)`), as MEMBERS and PROCESSES do. `right_click` clears the hover, so without this the row would go dark under its menu.

## Phase 2: No hover overlay; code instead of role and number

- `rows.rs`: the first row's end becomes only the agent's code and the trailing inset, at rest and when lit. Remove the action buttons, the `Button` imports, `MIN_TITLE` and the action tries in `fitting_end`. Keep the rule that the code goes away when the row is too narrow to keep the title's lead. The end is right-aligned by construction, so the code ends at the row's right inset like RUS381's code columns. `QueueLink::Entry(index, 0..=2)` stays (code, branch, PR). Update the doc comments on `QueueLink::Entry`.
- `queue.rs`: remove `settle_queue_hover`, the `pointer` field, `note_queue_pointer` and its call in `app/panel_input.rs::panel_hover_at`. Nothing appears under a still pointer any more. Remove `EntryAction::short` (only the row used it), and update the module docs.
- `agents.rs`: `targets` returns `HashMap<String, QueueAgent>`, where `QueueAgent { id, code }` and `code` comes from `App::known_agent(id).code`. `QueueAgent::shown(label)` gives the code, else the trimmed label. `QueueLook::agents` changes type to match.
- `rows.rs::code` draws `shown` as the link. A label the app cannot resolve (another user's agent, already a code such as `CUR4`) stays plain text as before. **Decision:** no code is guessed from a definition abbreviation plus number, because registry prefixes are not always the abbreviation.
- `detail.rs::agent_fact` shows the same code, so the list and the detail name the agent alike.

## Phase 3: Terminal UI

The terminal gets the same right-click menu, since crossterm reports the right button and the code path is shared. Once the menu is open, its keys (Up, Down, Enter, Esc) work as in every menu. **Decision:** no new key opens the menu. Panels take no keys and letters go to the input, which `test_letters_type_into_the_input_and_run_no_action` pins. Without a mouse, the entry's detail (left click) still shows the actions as buttons. The code replaces the name, and clicking it opens the agent, as on the desktop.

## Phase 4: Tests

- Rewrite `renderer/tests/channel_queue_actions.rs` (terminal):
  - A hovered entry's first row shows its code and no `run next`, `cancel`, `requeue` or `let run`.
  - Right-clicking a failed, parked or waiting entry opens the menu with the right items, and the merged one has no queue actions.
  - Picking an item (by click and by Enter) sends exactly one `QueueAction` with the entry id and opens no page.
  - The entry stays lit under its menu.
  - The queue's hold and resume still work.
  - Letters still type into the input.
- Add to `renderer/tests/channel_queue_agents.rs`:
  - An entry whose label is the name `rust-engineer #36` shows `RE36` and not the name, right-aligned at the row's inset, and the detail shows `RE36` too.
  - Hovering it underlines it in the accent with `hovers_link()`, and a click sends `SelectAgent`/`FocusAgent` for `re`.
  - Choosing Open agent from the menu does the same.
- Add a new desktop test, `crates/surface/aura-desktop/src/shell/pointer/tests/queue_menu.rs`, registered in `tests/mod.rs`. It uses a channel with a member coded `RE37` named `rust-engineer #37` and a waiting entry pushed by that name:
  - Hovering the entry leaves the code on screen and shows no action words.
  - A right click there shows `Run next` and `Cancel`.
  - Clicking `Run next` sends a `prioritize` action, checked through `asked()`.
  - Clicking `RE37` puts the agent on screen (`active_agent_id`).

## Phase 5: Docs, changelog, checks

- In `docs/design-system.md`, replace the paragraph on entry buttons and `settle_queue_hover` with the new decision. Hover only lights the entry. The actions, Open agent and Open PR page are in the shared context menu. The top right is the agent's code as the chat's agent link, opening the agent the way chat codes do. State the terminal choice. Update the QUEUE section of `crates/ui/aura-ui-terminal/STYLEGUIDE.md` the same way.
- Add the changelog entry `repos/aura-harness/changelog.d/queue-list-right-click-actions-agent-cod-rus387.md` under "Changed".
- From `repos/aura-harness`, run:
  - `cargo fmt`
  - `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-terminal channel_queue context_menu` and the desktop's `cargo test -p aura-desktop queue`
  - `bash scripts/check_file_size.sh`
- Then `git_ship`. If the queue reports a conflict with RUS383's fold work, merge main and keep their fold changes.

## What could go wrong

- Other tests may assert the hover buttons or `rust-engineer` text: `merge_entry_panel.rs`, `channel_queue_live.rs` and `channel_queue_rows.rs`. Run the whole `channel_queue` filter and update the assertions to the new behaviour.
- `context_menu/mod.rs` is at 440 lines, which leaves room for two variants. If any file nears 500 lines, move the new code into `queue_menu.rs`.
