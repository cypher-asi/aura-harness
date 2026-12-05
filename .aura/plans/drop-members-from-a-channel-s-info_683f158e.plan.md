---
name: Drop MEMBERS from a channel's INFO
overview: Remove the MEMBERS section (its heading, the "N agents" line and the member tree) from a channel's INFO side tab, which the desktop paints from the terminal UI's renderer, and update the tests and docs that relied on it. The MEMBERS tab is untouched.
created_at: 2026-12-04T17:45:28Z
author: 725656910661b9cfe5885ca450db63a17eb971f346b05816b4ecfdc5a1206ed2
model: claude/claude-opus-5-5
machine: aura-rus368-7256
todos:
- id: start
  content: git_start_task for the INFO members removal
  status: pending
- id: enum
  content: Remove InfoSection::Members from folds.rs (enum, ALL, title) and fix its unit test
  status: pending
- id: render
  content: Drop the MEMBERS arm and tree-only code from renderer/channel_info.rs; simplify agent_item; update module doc
  status: pending
- id: tui-tests
  content: Update renderer/tests/channel_info.rs and wheel_hover_drag.rs
  status: pending
- id: desktop-tests
  content: Switch desktop fold tests from MEMBERS to AGENTS RUN
  status: pending
- id: docs
  content: Update STYLEGUIDE.md INFO and heading-count text; add changelog fragment
  status: pending
- id: verify
  content: Run fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, file-size script
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Drop MEMBERS from a channel's INFO

Remove the MEMBERS section (its heading, the "N agents" line and the member tree) from a channel's INFO side tab, which the desktop paints from the terminal UI's renderer, and update the tests and docs that relied on it. The MEMBERS tab is untouched.

## Todos

- [ ] git_start_task for the INFO members removal
- [ ] Remove InfoSection::Members from folds.rs (enum, ALL, title) and fix its unit test
- [ ] Drop the MEMBERS arm and tree-only code from renderer/channel_info.rs; simplify agent_item; update module doc
- [ ] Update renderer/tests/channel_info.rs and wheel_hover_drag.rs
- [ ] Switch desktop fold tests from MEMBERS to AGENTS RUN
- [ ] Update STYLEGUIDE.md INFO and heading-count text; add changelog fragment
- [ ] Run fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, file-size script
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How INFO is built today

A channel's INFO tab is drawn by `repos/aura-harness/crates/ui/aura-ui-terminal/src/renderer/channel_info.rs`, and the desktop paints the same list view, so one change covers both front ends. INFO walks `InfoSection::ALL` (in `src/app/apps/channels/folds.rs`): CHANNEL, COORDINATOR, MEMBERS, PROJECT, AGENTS RUN. Each section gets a foldable heading followed by its detail rows. MEMBERS adds an "N agents" line and then every member as a row on the spawn tree. Only MEMBERS uses the tree, through `spawn_guides` and the `tree` flag in `agent_item`.

## The change

- Remove `InfoSection::Members` from the enum, from `ALL` (which becomes `[Self; 4]`) and from `title()`. Because the sections come from `ALL`, the heading and its rows disappear without leaving a gap. PROJECT follows COORDINATOR directly, with no blank row between sections, as before.
- In `channel_info.rs`, delete the `InfoSection::Members` arm of `section_rows` and the tree logic it alone used. Specifically:
  - Remove the `tree` flag and the `nested` dot from `agent_item`, along with its `guides`.
  - Remove the `spawn_guides` import.
  - Change `agent_item` to take the member itself: `agent_item(app, member, codes, theme)`.
  - In COORDINATOR, keep an `Option<&AgentSummary>` in place of the index list. COORDINATOR still shows one agent row with its dot and code, so `code_width`, `member_dot`, `member_code` and `member_name` stay.
- Update the module doc at the top of `channel_info.rs`: drop "its members" from the prose and the MEMBERS lines from the sketch.
- Update `repos/aura-harness/crates/ui/aura-ui-terminal/STYLEGUIDE.md`:
  - In "A channel's INFO", the sections become COORDINATOR, PROJECT and AGENTS RUN.
  - In the heading-count paragraph, replace "INFO's MEMBERS says `N agents` already" with a reason that still holds, for example that each INFO section is one fact.
  - The agent-dot lines that mention INFO stay correct because COORDINATOR still shows a dot.

## Tests to update

Terminal UI (`aura-ui-terminal`):

- `src/renderer/tests/channel_info.rs`:
  - Drop the "2 agents" step from the order check in `test_channel_info_tab_shows_what_the_channel_is`.
  - Replace `test_channel_info_lists_its_members_each_with_a_dot` with a test that INFO lists no members. It reads INFO's column (the text between the last two `│`, as the blank-row test does) and asserts:
    - There is no MEMBERS heading and no "agents" count.
    - The subagent's row is absent.
    - The coordinator is one row with its `●` dot, right under COORDINATOR, and is followed directly by the PROJECT heading.
  - Drop "MEMBERS" from the heading list in `test_no_blank_row_sits_between_a_sections_content_and_the_next_heading`.
- `src/app/apps/channels/folds.rs`: the unit test uses `InfoSection::Coordinator` in place of `Members`.
- `src/app/tests/wheel_hover_drag.rs`: `a_selection_dragged_past_a_panel_that_fits_does_not_scroll_it` no longer folds MEMBERS. INFO fits now because it lists no members, even with the fixture's 40-odd members, so delete the toggle and reword the comment.

Desktop (`aura-desktop`):

- `src/shell/pointer/tests/side_folds.rs` (`info_sections_fold_with_the_one_motion`) and `fold_motion.rs` (`info_sections_move_smoothly`) click a "MEMBERS" heading. Change them to fold "AGENTS RUN" instead. "PROJECT" is not safe: `row_of` takes the first grid line containing the label, and the left panel's tab bar may read PROJECTS. If "AGENTS RUN", as the last section, shows no motion, fall back to `["COORDINATOR", "COORDINATOR"]`.
- `list_rows.rs` still finds at least 4 icons (four chevrons and the coordinator's dot), and `panel_docs.rs` only relies on CHANNEL and COORDINATOR, so both need no change. Run them anyway to confirm.

These files are separate from the ones the other members are editing (chat column gaps, copy button in chat headers, to-do drawer and queue rows), so no overlap is expected.

## Changelog and checks

- Add `repos/aura-harness/changelog.d/info-section-don-t-show-members-rus368.md` with a "Changed" entry: a channel's INFO no longer lists members, because the MEMBERS tab already shows them; it keeps CHANNEL, COORDINATOR, PROJECT and AGENTS RUN.
- Run from `repos/aura-harness`:
  - `cargo fmt --all`
  - `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-terminal`
  - `cargo test -p aura-desktop`
  - `bash scripts/check_file_size.sh`
- Then ship with `git_ship`.
