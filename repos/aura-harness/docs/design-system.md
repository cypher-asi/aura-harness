# Design system

The UI is built from one set of components, and their sizes, spacing,
colors and motion come from one place. A header, a row, an icon, a
button, a tab and a fold look and move the same in every panel. This
page lists the tokens, the components and the choices behind them, and
the places that still draw their own and should switch over.

Colors themselves come from the theme (`docs/theming.md`). The style
guide for the grays and tiers is `crates/ui/aura-ui-terminal/STYLEGUIDE.md`.
Paths below are under `repos/aura-harness/crates/`.

## Tokens

The renderer-agnostic tokens live in `ui/aura-ui/src/design.rs`
(`aura_ui::design`), so the desktop uses them directly. The color roles
over them live in `ui/aura-ui-widgets/src/design.rs`
(`aura_ui_widgets::design`, re-exported as `aura_ui_terminal::design`),
which re-exports the rest.

| Token | Value | Used for |
|---|---|---|
| `ROW_INSET` | 1 column | The blank a row or heading starts with inside its border, and leaves before the right border after a count, time or button. `components::ROW_INSET` is this token. |
| `ICON_COLUMNS` | 2 columns | A row's icon column: the aura ring, a two-cell icon, a fold chevron. `animation::AURA_WIDTH` is asserted equal to it. |
| `ICON_GAP` | 1 column | Between the icon column and the name. |
| `NAME_COLUMN` | 4 | Where every heading label and item name starts. |
| `HEADING_ROWS` | 1 | A heading is one row, with no blank row after its section's content. |
| `IconSize::Small` | 2 columns; 16 px at the default font | Rows, headings, small buttons. `IconSize::pixels` is the desktop's `shapes::icon::cell_size`. |
| `IconSize::Large` | 4 columns, a blank on each side; 16 px with 1 px lines, smaller in a tight box | Bars and large buttons. `IconSize::pixels` is `shapes::icon::boxed_size`. |
| `ButtonSize::Small` | padding 1 column each side, one row | Buttons in a row or heading. |
| `ButtonSize::Large` | padding 2 columns each side, one row | Buttons in a bar, dialog or page header. |
| `FOLD` | 150 ms | Every fold: a chevron turning and its list opening or closing. The desktop's `paint::TURN` is this token. |
| `fold_progress(since)` | cubic ease-out, 0 to 1 over `FOLD` | How far along a fold is. The desktop's `paint::eased` is this function. |
| `COPIED_FLASH` | 2 s | How long a copy button shows that it copied. |

| Color role | Theme field | Used for |
|---|---|---|
| `heading_text` | `list_secondary`, content face | A heading's label, in capitals at item size. |
| `item_text` | `list_primary`, content face | An item's name or title. |
| `icon_color` | `muted` | A chevron, a button's icon at rest. |
| `button_text` | `muted`, no fill | A button at rest. |
| `button_hover` | `list_primary` on `surface_hover` | A button under the pointer. |
| `button_done` | `success` | A button that just worked, such as a copy button's check. |

## Components

All in `ui/aura-ui-widgets/src/components/` unless noted.

- **`ListHeading`** (`list_heading.rs`): every heading and collapsible
  header. One row, filled border to border, the label in capitals in
  `heading_text` from `NAME_COLUMN`. A foldable heading puts its chevron
  (`Icon::FoldOpen`/`FoldClosed`) in the icon column. A plain heading
  leaves that column blank, so the two kinds line up with each other and
  with item rows. It can carry a count and a copy button at its right
  end (`with_count`, `with_button`). `button_columns` says where the
  button went, so the click can be handled before the heading's.
- **`list_row`** and friends (`list_row.rs`): every item row, with the
  icon column and name column above.
- **`IconView`** (`icon_view.rs`): an `Icon` at `IconSize::Small` or
  `Large`, padded to its columns, the hosted private-use character where
  the front end draws icons.
- **`Button`** (`button.rs`): an icon, a label, both, or a mark, at
  `ButtonSize::Small` or `Large`. It has rest, hover and done styles, and
  an optional content width so a button whose content changes keeps its
  width.
- **`CopyButton`** (`copy_button.rs`): the standard copy button.
  `CopyVariant::Labeled` reads `⧉ Copy`, then `✓ Copied`. `IconOnly`
  reads `⧉`, then `✓`. Both states take the same columns. The app side
  is `ui/aura-ui-terminal/src/app/copy_buttons.rs`: a panel records each
  button it draws (`App::add_copy_button`), a press on one is taken
  before anything else in the panel (`mouse.rs`, `press_panel`), the
  button shows the check at once, and the tick reverts it after
  `COPIED_FLASH`. A button something is drawn over is dropped, so a menu
  takes the click.
- **Tabs**: `ui/aura-ui-terminal/src/renderer/tabs/` in the terminal UI
  and `surface/aura-desktop/src/chrome/tabs/` in the desktop. Every
  tabbed panel bar draws its tabs with these.
- **Fold motion**: `surface/aura-desktop/src/shell/pointer/turn.rs` and
  `fold.rs` turn a chevron and move its list over `FOLD`, eased by
  `fold_progress`, for every heading whose chevron flips on a click.
  `shell/pointer/tests/side_folds.rs` checks ACTIVE, ARCHIVED, an
  archived day and INFO's sections all fold with it. A fold done from
  the keyboard switches at once.

## Decisions

These were open questions, settled here. Change them here first.

- Header text is the secondary gray (`list_secondary`), in capitals, on
  the content face at item size. A heading's count stays `muted`.
- Plain and foldable headings start their label at `NAME_COLUMN`. Plain
  headings leave the icon column blank.
- A label with nothing after it may run to the border, as a name does.
  One followed by a count or button keeps a blank before them and the
  inset after.
- The two button sizes differ only in padding, 1 and 2 columns. Both are
  one row tall.
- A copy button keeps its width in both states. The copied state lasts
  2 s and is drawn in the accent.
- The copied mark is the `✓` glyph, not a new Carbon icon, which would
  need regenerated icon data.
- INFO's copy buttons (CHANNEL copies the `#slug`, PROJECT the folder
  when there is one) are always shown, not only on hover, so the button
  does not flicker as the pointer moves onto it.
- The LOG tab's button reads `Copy` like every other copy button (it
  read `Copy log`). It shows `✓ Copied` when clicked, not when the
  clipboard reports back.
- No blank row follows a section's content: removed between channel
  INFO's sections and above CHANNELS' group headings. The lists by day of
  QUEUE and HISTORY keep their blank row (`HeadingGap`,
  `DAY_HEADING_ROWS = 2`) until the merge-queue panel work lands. They
  are first in the rollout.
- Code-block and boot-log copy buttons are `components::CODE_COPY`, a
  labelled small `CopyButton` (`  ⧉ Copy  `, ten columns, the room
  `✓ Copied` takes). The chat's cached lines hold it at rest; its hover
  and copied states are painted over its cells each frame
  (`renderer/chat_panel/copies.rs`), keyed in the copy-button registry
  by the chat line it sits on (`CopyKey::ChatCode`), so a click shows
  `✓ Copied` at once without laying the block out again. The chat keeps
  its own hit list for the click (`CodeCopyHit`), as the code a button
  copies is not cloned every frame. `drop_covered_code_copies` compares
  the drawn text with the state it painted.
- The desktop native chat's code copy button stays an icon. A click
  covers it with the code box's shade and `✓` in the accent until
  `COPIED_FLASH` passes (`HostedChat::copied`, `CopyKey::NativeCode`).
- Every fold chevron in the chat column is `IconView::chevron`, the
  front end's Carbon chevron where it draws icons: step groups and steps,
  boot consoles, the LOG tab's rows, the flow canvas and timeline, the
  graph, the to-do drawer's rows.
- Step-group summaries (`Explored 4 files`) and the live tail stay in
  sentence case: they read as items, not headings.
- The list drawers' header row is a foldable `ListHeading` named TO-DO
  or QUEUE, its counts after the name (`ListHeading::with_detail`), and
  `+N more`, maximize and the fold toggle as small `Button`s at its right
  end (`ListHeading::with_actions`, placed by `action_columns`). Those
  two builders are the only additions to `ListHeading`.
- A queued message's actions are small `Button`s; Send Now reads
  `→ Send Now`, icon first, as every icon-and-label button does.
- The benchmark panel keeps its tab strip, which is the tabs
  component's (and keeps each picked tab's `✕`); only its fold toggle
  is a `Button`. The plan bar is an item row with no heading, so it is
  unchanged.
- The header and chrome buttons are small, not large: a bar's cells
  (`close_cell`, `expand_cell`, the padded `bar_end` cell) are three
  columns, a small icon button, and a large one would take two more
  columns per button from the tabs. The close and expand buttons beside
  each other read `⤢  ✕`, each with its own padding. The bars the
  terminal draws only appear where the front end draws none, so they
  show the plain glyphs.
- The app header's side toggle, the attach `+` and Stop keep their
  glyphs in the columns they had; the button's padding takes the blank
  that used to sit beside them, so each hit area grew by its padding
  (the attach button is three columns, Stop eight). A front end that
  draws icons still draws the `+` across its cell and the next.
- The chat panel's view header titles (`renderer/detail/`: a process's
  kind, a status in capitals) are a bar's title and status in the
  status's color, not list headings, so they keep their colors.
  `renderer/plan_doc/` draws no hand-made headings or chevrons.

## Rollout inventory

Each place below still draws its own header, row, icon, button, tab or
fold and should switch to the components above. Paths are under
`ui/aura-ui-terminal/src/` unless they start with a crate.

### Left panel (agents panel)

- `renderer/agents/projects.rs`: project rows are headers over their
  agents but draw as items in `list_primary`, and their `+` is a bare
  glyph. Move them to `heading_text`, and the `+` to `Button`/`IconView`.
- `renderer/agents/mod.rs`: the panel's top tabs are already the tabs
  component; its icon tabs (archive, plug, wrench) go to `IconView`
  Large.
- `renderer/agents/roster.rs`, `renderer/agents/workflows.rs`,
  `renderer/agents/integrations.rs`,
  `renderer/agents/integrations/vault.rs` (the pinned `‹ Vault` row),
  `renderer/agents/archive.rs`, `renderer/agents/channels.rs` and
  `renderer/agents/bench/`: the New rows' `+`, back marks and row
  actions go to `Button` or `IconView`.
- `ui/aura-ui-widgets/src/components/agent_row.rs` (`AgentButton`):
  becomes a `Button` with `ButtonContent::Icon`.
- `renderer/side_list.rs`, `renderer/agents/drop_marks.rs`: check the
  row spacing against the tokens.

### Info and side panel

- `renderer/channel_queue/` (`list.rs`, `rows.rs`, `detail.rs`,
  `history.rs`) and `app/apps/channels/queue_rows.rs`: day headings
  without their blank row, action links as `Button`s. This waits on the
  merge-queue panel work.
- `renderer/channel_history.rs`, `renderer/day_heading.rs`,
  `app/days.rs` (`DAY_HEADING_ROWS`): day headings without their blank
  row.
- `renderer/channel_side.rs`, `renderer/members.rs`: member fold markers
  are hand-drawn chevrons.
- `renderer/inbox/`, `renderer/memory.rs`, `renderer/processes.rs`,
  `renderer/policies.rs`, `renderer/record_panel.rs`: headers drawn with
  `to_uppercase` or hand-drawn chevrons go to `ListHeading`.
- `renderer/host_tab.rs`: hand-drawn buttons go to `Button`.
- `renderer/repo_tab/strip.rs`: the filter strip borrows `tab_style`. It
  should be the tabs component. `renderer/repo_tab/rows.rs` has
  hand-drawn chevrons.
- `renderer/sandbox.rs`, `renderer/tasks/` (`mod.rs`, `mark.rs`):
  hand-drawn chevrons and marks.

### Chat column

Done: the copy buttons, chevrons, drawer headers and their buttons, and
the input's attach and Stop buttons are on the components above, in the
terminal UI and the desktop native chat (see Decisions). `app/chat_tabs/`
was already on the tabs component.

### Header and chrome

Done: the panel header's expand, restore, close and scope buttons, the
chat bar's expand button, the to-do drawer's maximize, the app header's
side-panel toggle and the input's attach and Stop buttons are `Button`s
(see Decisions). `renderer/chrome.rs` and aura-ui-widgets'
`components/header.rs` draw no icon buttons, so they are unchanged.

### Settings, Home and Profile

- `renderer/shell/page.rs`, `app/shell/page.rs` (`PageRow`),
  `app/settings/`, `app/profile.rs`: page section headings go to
  `ListHeading`, row actions to `Button`.
- `renderer/shell/dock.rs`: each dock icon is a 2-column by 1-row area
  with no hover text (RUS281), as square as the grid allows. It becomes
  the square icon-only button: an `IconView` Small (`ICON_COLUMNS`, one
  row) with a `Button`'s hover fill and no side padding, which the
  desktop draws exactly square (`IconSize::Small.pixels`).

### Menus and dialogs

- `renderer/modals/` (`approval.rs`, `channel_form.rs`, `context.rs`,
  `folder_picker.rs`, `help.rs`, `model_selector.rs`, `power.rs`,
  `project_info.rs`), `ui/aura-ui-widgets/src/components/modal/`
  (`choice_line`): choice buttons go to `Button` Large, and headings in
  capitals to `heading_text`.
- `renderer/context_menu.rs`, `renderer/slash_menu.rs`,
  `renderer/mention_menu.rs`, `ui/aura-ui-widgets/src/components/menu/`:
  check the row columns against `NAME_COLUMN`.

### Desktop

- `surface/aura-desktop/src/chat/code.rs`: done, the native chat's copy
  button shows `✓` at once and reverts after `COPIED_FLASH`.
- `surface/aura-desktop/src/chrome/tabs/`, `tab_bar.rs`: the tab swipe
  should use the design motion.
- `surface/aura-desktop/src/chat/fold.rs`: already on `FOLD` and
  `fold_progress` through `paint::TURN` and `eased`.
