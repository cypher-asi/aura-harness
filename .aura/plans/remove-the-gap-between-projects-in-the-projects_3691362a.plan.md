---
name: Remove the gap between projects in the PROJECTS list
overview: Drop the blank `ProjectListRow::Gap` row that `App::project_rows` puts before every project after the first, so project headers sit right under the previous project's last row in both the terminal UI and the desktop app, and update the tests that expected it.
created_at: 2026-12-02T06:53:59Z
author: f2e6f2046c0348f5e280a3c4dc9be1dbc1800dc219a952f94638fb2ec96c0ba9
model: claude/claude-opus-5-5
machine: aura-rus224-f2e6
todos:
- id: remove-variant
  content: Remove ProjectListRow::Gap and its emission in project_rows (tree.rs, hit_targets.rs)
  status: pending
- id: fix-matches
  content: Drop Gap arms in projects.rs, mod.rs, mouse.rs, project_drag.rs; simplify drop_line_at and docs
  status: pending
- id: fix-tests
  content: Update terminal tests (agent_records, projects_and_agent_buttons, roster, agents_header, drag/folding/menus) for the new row indices
  status: pending
- id: desktop-test
  content: Update aura-desktop panel_projects test to assert no blank row
  status: pending
- id: regression-test
  content: 'Add project_rows regression test: headers follow the previous project''s last row'
  status: pending
- id: changelog
  content: Add changelog.d entry for the branch
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, file-size check, then git_ship
  status: pending
---

# Remove the gap between projects in the PROJECTS list

Drop the blank `ProjectListRow::Gap` row that `App::project_rows` puts before every project after the first, so project headers sit right under the previous project's last row in both the terminal UI and the desktop app, and update the tests that expected it.

## Todos

- [ ] Remove ProjectListRow::Gap and its emission in project_rows (tree.rs, hit_targets.rs)
- [ ] Drop Gap arms in projects.rs, mod.rs, mouse.rs, project_drag.rs; simplify drop_line_at and docs
- [ ] Update terminal tests (agent_records, projects_and_agent_buttons, roster, agents_header, drag/folding/menus) for the new row indices
- [ ] Update aura-desktop panel_projects test to assert no blank row
- [ ] Add project_rows regression test: headers follow the previous project's last row
- [ ] Add changelog.d entry for the branch
- [ ] Run fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, file-size check, then git_ship

<!-- end of generated header: edit below -->

## Where the gap comes from

The blank row is not padding in the renderer. `App::project_rows` in `repos/aura-harness/crates/ui/aura-ui-terminal/src/app/apps/projects/tree.rs` pushes a `ProjectListRow::Gap` before every project header (and every empty project) except the first. `build_swarm_rows` in `renderer/agents/projects.rs` turns each `Gap` into a `ListRow::Blank`. The desktop app does not build its own list: it paints PROJECTS from the same `ListView` (`aura-desktop/src/shell/snapshot/panel_projects.rs` checks this). So removing the row at the source fixes both front ends. Row height, vertical centering and hover/selection come from `ListItem` and the list painter, and this change does not touch them.

## The change

Remove the `Gap` variant from `ProjectListRow` (`app/hit_targets.rs`) altogether rather than just no longer emitting it. That way no dead branch stays behind, and the compiler finds every place that matched on it.

- In `tree.rs`, delete the `gap` closure and its three calls in `project_rows`, update its doc comment, and remove `Gap` from the match in `toggle_project`.
- In `renderer/agents/projects.rs`, delete the `Gap => ListRow::Blank` arm, and in the doc diagram remove the blank line between WEBSITE's agents and RESEARCHER.
- In `renderer/agents/drop_marks.rs`, `drop_line_at` no longer has a gap row to draw a rule across, so it always returns `DropLine::Under(edge - 1)`, and `None` above the first row. Update the module and function docs to match. `DropLine::Rule` in `aura-ui-widgets` stays as public API with its own test. Only its doc comment ("between two projects") gets a more general wording.
- In `app/project_drag.rs`, drop `Gap` from the matches in `project_at_row`, `selected_row_key` and `restore_selected_row`, and drop the module doc's mention of the gap.
- In `app/apps/projects/mod.rs` and `mouse.rs`, drop `Gap` from the match arms, and in the `select_agent_row` doc remove "and gaps".

## Tests to update

Every row index after the first project moves up by one for each gap removed. The work is to run the crate's tests and fix what was written for the old layout. Known spots:

- `app/tests/agent_records.rs` (three expected row lists) and `app/tests/projects_and_agent_buttons.rs` (one): remove the `ProjectListRow::Gap` entries.
- `app/tests/roster.rs` around line 330 hovers the gap row and expects no hover. Point that check at a spot that is really off the list (for example below the last listed row, above the pinned "+ New project"), or rewrite it to assert that the row after the last agent is the next project header.
- `renderer/tests/agents_header.rs`: `ProjectRows::gap_row` and the `ProjectListRow::Gap` assertion in `check_selection_spans_the_panel` go. The no-hover parking spot becomes a row outside the list, and the assertion becomes "the row after the selected agent is the next project header".
- `renderer/tests/roster.rs` (lines 176 and 186): change the comments and the row-distance checks from "one blank line between projects" to the next project header coming right after the previous project's last row.
- Fix any failing hard-coded pointer rows in `app/tests/drag_and_click.rs`, `app/tests/folding.rs`, `renderer/tests/drag_scroll.rs` and `app/context_menu/tests/menus.rs`.
- `aura-desktop/src/shell/snapshot/panel_projects.rs`: change the assertion to "no `ListRow::Blank` in the list", and add that the second project's header comes right after Agent01's spawn row. Update the module doc.

Add a focused regression test in `app/tests/agent_records.rs` (or next to the existing `project_rows` tests) with two expanded projects, one collapsed project and one empty project. It asserts that `project_rows()` holds no blank rows and that each header directly follows the previous project's last row.

## Shipping

I work on the current branch, `aura/remove-gap-between-projects-in-projects-rus224`, which was already made for this task. I add `repos/aura-harness/changelog.d/remove-gap-between-projects-in-projects-rus224.md` with a "Changed" entry: projects in the PROJECTS list sit right under each other with no blank row between them, in the terminal and the desktop app. From `repos/aura-harness` I run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh`, then `git_ship`.
