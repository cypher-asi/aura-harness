---
name: 'Queue tab: show owner as agent code'
overview: Make every owner shown in the channel's QUEUE tab (row, entry detail, entry modal, right-click menu) read as the agent's code, such as RUS515 or ENG30. The hub records codes for new entries, and the terminal UI, which the desktop app draws too, works out a code for older or unknown labels so the owner is never shown as a name or left blank.
created_at: 2026-12-06T01:57:17Z
author: 0652a5c704cf4e9bcf170cef133e1cb1c7264d534a87f32ae4337825be6e00bf
model: claude/claude-opus-5-5
machine: aura-rus534-0652
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: hub-codes
  content: 'aura-app: owner_label helper in factory/scan.rs, used by origin_of and solo_folders, with a unit test'
  status: pending
- id: resolver
  content: 'aura-ui-terminal: queue_owner module (App::queue_owner + pure owner_code) and is_code pub(crate)'
  status: pending
- id: renderer
  content: Rewire channel_queue agents.rs, rows.rs, detail.rs, modal.rs and queue_menu.rs to the resolver
  status: pending
- id: tui-tests
  content: Unit tests for owner_code and renderer tests in channel_queue_owners.rs
  status: pending
- id: desktop-test
  content: Desktop test queue_owner_codes.rs showing RUS515 and ENG30
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, file-size check and the three crates' tests
  status: pending
- id: ship
  content: Add the changelog.d entry and git_ship
  status: pending
---

# Queue tab: show owner as agent code

Make every owner shown in the channel's QUEUE tab (row, entry detail, entry modal, right-click menu) read as the agent's code, such as RUS515 or ENG30. The hub records codes for new entries, and the terminal UI, which the desktop app draws too, works out a code for older or unknown labels so the owner is never shown as a name or left blank.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] aura-app: owner_label helper in factory/scan.rs, used by origin_of and solo_folders, with a unit test
- [ ] aura-ui-terminal: queue_owner module (App::queue_owner + pure owner_code) and is_code pub(crate)
- [ ] Rewire channel_queue agents.rs, rows.rs, detail.rs, modal.rs and queue_menu.rs to the resolver
- [ ] Unit tests for owner_code and renderer tests in channel_queue_owners.rs
- [ ] Desktop test queue_owner_codes.rs showing RUS515 and ENG30
- [ ] Run fmt, clippy -D warnings, file-size check and the three crates' tests
- [ ] Add the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## Why names show today

QUEUE shows `MergeEntryView.agent`, which the hub fills from `Origin.agent_name`. For pushes, `origin_of` in `crates/surface/aura-app/src/event_loop/factory/service.rs` stores the registry **name** (`rust-engineer #515`). Entries found on GitHub or by the cloud runner start with the code, but `fill_origin` then replaces it with `origin_of`'s name when the hub copies the entry from the runner. The merge credit (`local_credit(code)`) expects a code too, so storing the name is wrong there as well.

The UI already tries to turn names into codes: `renderer/channel_queue/agents.rs::targets` uses `agent_link_target` and `known_agent`. Those only cover listed agents, the archive list and channels' current members. An archived channel member, an old entry, or a member without a code falls through, so the raw label shows (`rust-engineer #515`, `engineer #30`). The desktop app (`aura-desktop`) draws the same `aura-ui-terminal` renderer, so one fix covers both apps.

## Part 1: The hub records codes

- Add `owner_label(code: Option<&str>, name: &str) -> String` in `factory/scan.rs`, next to `owner_of`. It returns the agent's code when it has a non-empty one, else its name. Unit-test it there.
- In `service.rs::origin_of`, change `.map(|found| found.name.clone())` to `.map(|found| owner_label(found.code.as_deref(), &found.name))`. This stays one line, which matters because the file is at the 500-line limit.
- In `factory/overlap.rs::solo_folders`, use the same helper so worktree overlap lines ("worktree aura/x (RUS5): …") name the code.

New entries, the overlap lines built from them, the merge credit and the chat outcome lines then all carry the code. Lines already built for entries in flight keep the old name until those entries finish. The UI does not rewrite those overlap strings.

## Part 2: One owner resolver in the terminal UI

A new module `crates/ui/aura-ui-terminal/src/app/apps/channels/queue_owner/` (`mod.rs` plus `tests.rs`) gets one line in `channels/mod.rs` (`mod queue_owner;`). It defines `QueueOwner { code: String, agent_id: Option<String> }` and `App::queue_owner(&self, entry: &MergeEntryView) -> Option<QueueOwner>`. It resolves in this order and stops at the first step that works:

1. **A known agent.** The label goes through `agent_link_target` (listed, archived, a channel's member). If that finds nothing, it is checked against every channel's `archived_members` by name or code. The agent's own `code` wins. This is the same field MEMBERS shows first in `channel_member_code`.
2. **A pure derivation.** `owner_code(label, branch, abbreviation_of)` has no `App`:
   - A label that is already a code (capitals then digits) is used as is. `is_code` in `app/agent_links/mod.rs` becomes `pub(crate)` for this, a one-word change.
   - `<definition> #<n>` gets the definition's roster abbreviation from `App::definitions()`, the same source as `channel_member_code`. So `rust-engineer #515` becomes `RUS515` and `engineer #30` becomes `ENG30`.
   - Otherwise it uses the code the entry's branch ends with (`aura/<task>-rus515` gives `RUS515`). If the label has a number, the branch code's number must match it.
3. **The label as given**, trimmed. An entry with no label still gets its branch's code. The owner is `None` only when the entry has neither a label nor a code in its branch, which matches today's empty right end.

When step 1 did not set `agent_id`, the code from step 2 is looked up with `agent_codes().id_of(code)`. That way an old name-labelled entry still links to the agent if the app knows the agent by its code.

The registry's own prefix rules (`REN` for rust-engineer) are deliberately **not** reimplemented. The user's registry uses `RUS`, and only the roster abbreviation and the agents' stored codes are trustworthy.

## Part 3: The queue tab draws only the resolver's answer

- In `renderer/channel_queue/agents.rs`, `targets(app)` becomes a map from entry id to `QueueOwner`, built from `app.queue_owner(entry)`. `QueueAgent` and its `shown` go away. A helper `owner_of(look, entry) -> Option<(&str, Option<&str>)>` returns the code and the agent id. Without an app's map (`QueueLook::at`, used in renderer unit tests), it falls back to the trimmed label.
- In `rows.rs`, `end_of` and `code` draw the code from `owner_of`: as the chat's agent link when there is an id, plain otherwise. Doc comments are updated to match.
- In `detail.rs`, `agent_fact` takes the entry instead of a label. Both `entry_facts` and `modal.rs::who_and_when` call it that way, so the side detail and the modal both show the code.
- In `app/apps/channels/queue_menu.rs`, `queue_entry_agent` uses `queue_owner(entry)?.agent_id`, so "Open agent" matches what the row links.

## Tests

- Table-driven unit tests for `owner_code` in `queue_owner/tests.rs`:
  - an existing code;
  - `rust-engineer #515` to `RUS515` and `engineer #30` to `ENG30` with roster abbreviations;
  - a branch-code fallback;
  - a branch whose number disagrees, which falls back to the label;
  - an empty label with a coded branch;
  - a label with nothing to derive.
- A new `renderer/tests/channel_queue_owners.rs`, registered in `renderer/tests/mod.rs`, covering:
  - a resolved listed member, whose name-labelled entry shows its code as a link in the row and the modal;
  - an archived channel member, labelled `rust-engineer #515`, which shows `RUS515` plain;
  - unknown permanent agents of two kinds, `rust-engineer #77` and `engineer #30`, derived through definitions set with `UiCommand::SetAgentDefinitions`;
  - an owner that can't be resolved, which shows its label and never a blank.
- The existing `channel_queue_agents.rs` tests (RE36 link, unknown `RUS999` plain, menu "Open agent") must keep passing unchanged.
- A desktop test `crates/surface/aura-desktop/src/shell/pointer/tests/queue_owner_codes.rs`, registered in that `tests/mod.rs`, uses `channel_queue_stage`. With entries labelled `rust-engineer #515` (an archived member coded `RUS515`) and `engineer #30` (definitions give `ENG`), it asserts the window shows `RUS515` and `ENG30` and neither name.
- A unit test for `owner_label` in aura-app.

## Checks and shipping

Start with `git_start_task`. From `repos/aura-harness`, run:

- `cargo fmt --all`
- `cargo clippy -p aura-ui-terminal -p aura-desktop -p aura-app --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `cargo test -p aura-app factory::`
- `bash scripts/check_file_size.sh`

Write `repos/aura-harness/changelog.d/<branch-last-part>.md`, then `git_ship`. The members panel modal (RUS532) and composer # mentions (RUS533) are left alone. The only shared files touched are a one-line `mod` addition in `channels/mod.rs` and `is_code` going `pub(crate)`.
