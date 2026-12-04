---
name: 'DS rollout: left panel'
overview: 'Move the agents panel (left panel) onto RUS277''s shared design-system pieces: project rows styled as headings with a Button `+`, every New row''s `+` and fold chevron as an IconView Small in the icon gray, the agent archive action as a Small Button, and the bar''s icon tabs pinned to the IconView Large box, with tests for alignment, sizes and gray.'
created_at: 2026-12-03T08:09:26Z
author: 19b8e8f37eeb90a9aa879a351ad0eb9c8a5a61179652adc8636cbbb5debaf15f
model: claude/claude-opus-5-5
machine: aura-rus286-19b8
todos:
- id: merge-base
  content: Merge origin/aura/consistent-ui-components-rus277 into the branch
  status: pending
- id: view-additions
  content: Add ListItem.heading, RowEnd::Button, ItemButton{kind,hovered}; drop end_color
  status: pending
- id: agent-button
  content: AgentButton -> Button (Icon::Archive, Small); offsets/hit zones from Button width; list_row takes Style
  status: pending
- id: helpers
  content: Add row_icon/new_row helpers in renderer/agents/mod.rs; update module doc
  status: pending
- id: projects
  content: 'Projects: heading_text names, project_add_button Button +, fold icons, shared new row'
  status: pending
- id: other-lists
  content: Roster, workflows, channels, bench, vault, integrations, archive onto row_icon/new_row/fold icons
  status: pending
- id: tests
  content: Add left_panel_design tests, drop_marks unit test; update affected terminal, widgets and desktop tests
  status: pending
- id: docs
  content: Record decisions in docs/design-system.md; write changelog.d entry
  status: pending
- id: verify-ship
  content: fmt, clippy -D warnings, tests, file-size check; git_ship
  status: pending
---

# DS rollout: left panel

Move the agents panel (left panel) onto RUS277's shared design-system pieces: project rows styled as headings with a Button `+`, every New row's `+` and fold chevron as an IconView Small in the icon gray, the agent archive action as a Small Button, and the bar's icon tabs pinned to the IconView Large box, with tests for alignment, sizes and gray.

## Todos

- [ ] Merge origin/aura/consistent-ui-components-rus277 into the branch
- [ ] Add ListItem.heading, RowEnd::Button, ItemButton{kind,hovered}; drop end_color
- [ ] AgentButton -> Button (Icon::Archive, Small); offsets/hit zones from Button width; list_row takes Style
- [ ] Add row_icon/new_row helpers in renderer/agents/mod.rs; update module doc
- [ ] Projects: heading_text names, project_add_button Button +, fold icons, shared new row
- [ ] Roster, workflows, channels, bench, vault, integrations, archive onto row_icon/new_row/fold icons
- [ ] Add left_panel_design tests, drop_marks unit test; update affected terminal, widgets and desktop tests
- [ ] Record decisions in docs/design-system.md; write changelog.d entry
- [ ] fmt, clippy -D warnings, tests, file-size check; git_ship

<!-- end of generated header: edit below -->

## Where this starts

RUS277's branch `aura/consistent-ui-components-rus277` has not landed on main yet (checked: `git merge-base --is-ancestor` fails). My branch `aura/ds-rollout-left-panel-rus286` is a fresh, empty branch off main. I'll merge `origin/aura/consistent-ui-components-rus277` into it first. That brings in `aura_ui::design`, `aura_ui_widgets::design` (re-exported as `crate::design`), `IconView`, `Button`, `CopyButton`, `ListHeading` and `docs/design-system.md`. `git_ship` merges main in before it pushes. All paths below are under `repos/aura-harness/crates/ui/`.

## What the inventory asks, and what each piece becomes

The doc's "Left panel" section lists what to change. Most items fit the existing view types once a few small things are added. None of RUS277's components change shape.

- **Project rows** (`aura-ui-terminal/src/renderer/agents/projects.rs`) stay `ListItem`s, as the doc says. They keep their folder icon, the spinner, drag and fold. Their name gets `design::heading_text`. They are already in capitals and already start at `NAME_COLUMN`, behind the folder in the icon column. The bare `+` end (`RowEnd::Text` plus `end_color`) becomes a `Button` with `ButtonContent::Icon(Icon::Add)` at `ButtonSize::Small`, lit through `with_hover` while the pointer is on it. Its right padding is the row inset.
- **New rows** (channels, projects, roster, workflows, bench, and the vault's "Add secret…") all go through one helper in `renderer/agents/mod.rs`. It is `row_icon(app, icon, theme) -> StatusIcon`, built from `IconView::new(icon, IconSize::Small, design::icon_color(theme)).text(app.host_icons())`, plus `new_row(app, state, label, theme) -> ListItem`. Today the `+` is `list_primary` in four lists and `muted` in two, and the vault writes a literal `"+"`. All six will use the icon gray. A selected row still takes `on_selection` through the cell's icon color.
- **Back and forward marks.** The integrations list's `› Vault` becomes `Icon::Submenu` through `row_icon`. The vault audit's `‹ Vault` keeps its `‹` glyph, drawn in `design::icon_color` in the icon column, because Carbon has no back icon in the set. This follows the doc's own rule against adding icon data, the same rule it applied to `✓`. A new codepoint could also collide with the other three rollouts.
- **Fold chevrons in item rows.** PROJECTS' agent markers and ARCHIVE's agent markers are hand-written `"▸"`/`"▾"` today. They become `Icon::FoldClosed`/`FoldOpen` through `row_icon`, matching `ListHeading`'s chevrons in the same lists. The desktop's turning chevron already recognises the Carbon codepoints (`aura-desktop/src/shapes/mod.rs`). BENCH keeps its chevron after the name, because its icon column holds the bench's state dot. That choice is recorded.
- **The agent archive button** (`aura-ui-widgets/src/components/agent_row.rs`). `AgentButton` gets `button(self) -> Button`: `ButtonContent::Icon(Icon::Archive)` at `ButtonSize::Small`. It replaces `glyph`, `label`, `drawn` and `AGENT_ARCHIVE_GLYPH`. `agent_button_offset` and `agent_button_at` measure from `Button::width()` and `ButtonSize::padding()`. The click zone is the whole button. The terminal then shows the archive box `📦` instead of `✕`, matching the ARCHIVE tab, and the desktop keeps drawing `Archive`.
- **Top-tab icons** (`renderer/agents/mod.rs`). The bar is the shared tabs component. When padded, its icon cell is the glyph's 2 columns plus `BUTTON_PADDING`, which is exactly an `IconView` Large box. Making `IconTab` hold an `IconView` would change the tabs component that the side panel also uses, so it stays as it is. A test pins each padded icon cell to `IconSize::Large.columns()` wide, reading `IconView::new(icon, IconSize::Large, _).text(hosted)`. The desktop already draws them at `IconSize::Large` (`boxed_size`).
- **Spacing check.** `renderer/side_list.rs` draws no rows of its own: rows go through `list_row`, which uses `ROW_INSET`, `ICON_COLUMNS` and `ICON_GAP`. Its one spacing value, `EMPTY_INDENT = 2` for empty messages, is not a row. Moving it would shift every side panel's empty state, which belongs to the other rollouts, so it stays and the choice is recorded. `renderer/agents/drop_marks.rs` draws on row edges (`DropLine::Under`) and adds no blank row, which fits `HEADING_ROWS`. It gets a unit test.

## The small additions this needs

These are all additive and live outside RUS277's component files except `agent_row.rs`, which is in my section.

- `aura-ui-terminal/src/view/item.rs`:
  - `ListItem` gets `heading: bool`. When it is set, `name_line` styles the name with `fill_style(theme, state, design::heading_text(theme))` instead of `cell_style`, which would force `list_primary`.
  - `RowEnd` gets `Button(Button)`. `name_line` lays the row out `button.width()` columns narrower with an empty end, then appends `button.span(theme, self.icons, fill)`.
  - `ItemButton` becomes `{ kind: AgentButton, hovered: bool }`. Its style is `kind.button().with_hover(hovered).style(theme)`, or `on_selection` on a selected row as today.
  - `end_color` goes away, since projects were its only user.
- `aura-ui-widgets/src/components/list_row.rs`: `tree_row`, `indented_row` and `end_spans` take buttons as `(&[(AgentButton, Style)], bool)` instead of `Color`, and draw `button.button().text(icons)`.
- `aura-ui-terminal/src/app/mod.rs`: `PROJECT_ADD_WIDTH` is replaced by `project_add_button() -> Button`. The renderer draws that button and `project_add_at` hit-tests with its width, so the two can't drift apart.
- `renderer/agents/mod.rs`: update the module doc. A header (a project, a day) now starts at the name column, in heading-gray capitals.

## Tests

The new file is `aura-ui-terminal/src/renderer/tests/left_panel_design.rs`, registered in `renderer/tests/mod.rs`. It renders the panel and checks:

- Every New row's `+` is at column `ROW_INSET` in `design::icon_color`, and its label starts at `NAME_COLUMN`. This covers channels, projects, roster, workflows, bench and the vault.
- A project row's name starts at `NAME_COLUMN` in `list_secondary` capitals. Its `+` button takes `Button::width()` columns, ending one column (`ROW_INSET`) from the border. It is muted at rest and `button_hover` under the pointer.
- A hovered agent row shows the archive `Button`'s text at `agent_button_offset`, and that column hit-tests to `AgentButton::Archive`.
- The agents bar's icon tabs are `IconSize::Large.columns()` wide and read the `IconView` Large text.
- Chevrons on PROJECTS and ARCHIVE agent rows are the fold icons' glyphs in the icon column. The vault and integrations marks are in the icon column at the icon gray.

Existing tests are updated where they spell out the old glyphs or offsets:

- `app/tests/projects_and_agent_buttons.rs`, `renderer/tests/agent_codes.rs` and `renderer/tests/hosted_icons.rs`.
- `aura-ui-widgets/src/components/list_row/tests.rs`, plus unit tests in `agent_row.rs` for the button offsets.
- In aura-desktop, `shell/snapshot/panel_projects.rs`: `end_color.is_some()` becomes a check that the end is a hovered `RowEnd::Button`.

## Docs, changelog and checks

- `docs/design-system.md`: mark the Left panel items done, and add these decisions: the `‹` mark, BENCH's chevron, the icon-tab box, `EMPTY_INDENT`, `📦` for the archive button, and roster's `@` and channels' `#` staying as text marks. A text mark is a glyph drawn as text, not an `Icon`; changing those two isn't in the inventory.
- `repos/aura-harness/changelog.d/ds-rollout-left-panel-rus286.md`.
- From `repos/aura-harness`, run:
  - `cargo fmt --all`
  - `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
  - `bash scripts/check_file_size.sh` (`projects.rs` is at 463 lines, so its New-row code moves into the shared helper)
- Then `git_ship`.

## What could go wrong

- `RowEnd::Button` and `ListItem.heading` are new in `view/item.rs`. Another rollout may add something similar there, so I'll name it in the report so the others can reuse it.
- The archive glyph change moves button columns, so offset tests must follow `Button::width()`, not hard-coded numbers.
- If aura-desktop can't build on this machine, I'll say so and run what does build.
