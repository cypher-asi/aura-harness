# Design system

The UI is drawn through zui (`repos/zui`, its design in
`repos/zui/docs/design.md`): every part of the terminal UI and the
desktop window is a node tree or a display list that zui lays out,
styles and paints, and nothing paints cells or quads outside it. A
header, a row, an icon, a button, a tab and a fold look and move the
same in every panel because their sizes, spacing, colours and motion
come from one place. This page lists the tokens, how zui carries them,
the components and the choices behind them.

Colors themselves come from the theme (`docs/theming.md`). The style
guide for the grays and tiers is `crates/ui/aura-ui-terminal/STYLEGUIDE.md`.
Paths below are under `repos/aura-harness/crates/`.

## How the UI draws through zui

- **Tokens.** The sizes, spacing and motion below are zui tokens
  (`aura_ui::zui_look`), and the aura theme's colours are a zui theme
  over `ThemeColors` (`aura_ui_widgets::zui_look::theme`, the desktop's
  `zui_paint::theme` in pixels). A component's look is rules of that
  theme; the kit's components (`zui::kit`) bring their own rules, which
  the aura theme lays its tokens over.
- **Components.** Kit components (`Tabs`, `Menu`, `Modal`, `TextInput`,
  `Divider` on `Drag`, ...) and the app's own, each a module whose root
  is the logic, `view.rs` the node tree and `style.rs` its tokens and
  rules (the title bar, the panel chrome, the overview, the lightbox).
- **The bridge to cells.** `aura_ui_widgets::zui_look` paints a display
  list into a ratatui buffer: `cells::paint_in`, the line bridge
  (`lines::draw`, ratatui `Line`s as runs), boxes with words on their
  border (`frame::draw_box`, `draw_titled`), single cells and laid-out
  paragraphs (`cell_lines`). Every terminal colour paints back exactly
  (`TermColors`).
- **The bridge to pixels.** `aura_desktop::zui_paint` paints a display
  list as the window's quads (boxes, borders, text, icons, clips,
  layers); pieces placed by the pixel go through it too
  (`rgba_box`, `rgba_quads`, `icon`).
- **Motion.** One curve: `FOLD_MOTION` (`FOLD` on cubic ease-out) as a
  zui `MotionSpec`. A fold is a `Transition<f32>` on it, turning round
  with `retarget`; an opening or closing card a `Presence`; a flash a
  `Flash`. The app keeps no motion code of its own.
- **Regions instead of marks.** A cell a front end paints its own way
  (content-face words, a centred icon glyph, a held shimmer) is tagged
  while a frame is drawn, and the tags are taken out as `CellRun`s
  (`zui_look::regions::collect`) before the frame leaves the terminal
  UI. The desktop reads the runs, never a cell's underline colour; the
  tags are private to `aura-ui-widgets`.
- **The check.** `aura-desktop/tests/it/zui_only` fails when a UI file
  paints quads or cells outside zui's backend. Its allowlist is empty.
- **Goldens.** Cell goldens (`aura-ui-terminal/src/app/tests/golden`)
  and pixel goldens (`aura-desktop/src/golden`) pin how the UI looks.
  Named goldens (`chrome`, `primitives`, the PNGs) are kept whole. The
  witnessed ones follow one rule: each watched test module keeps one
  screen, its first test's by name; a test fails on any other, and
  `AURA_TRIM_GOLDENS=1` deletes them.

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
| `ICON_GAP` | 1 column | Between the icon column and the name, and between a button's icon and its label: a `Button` with an icon and words (`ButtonContent::IconLabel`) is the icon's `IconSize::Small` columns (`ICON_COLUMNS`), this gap, then the label, as `⧉··Copy`. The desktop draws the icon across its two cells, so the gap is a blank cell it never inks. |
| `BUTTON_GAP` | 1 column | Between two buttons side by side, past the padding each has: a heading's actions and the copy button after them (`ListHeading::action_columns`), a document's buttons (`Info::buttons`). On the desktop it keeps neighbouring hover fills apart. |
| `NAME_COLUMN` | 4 | Where every heading label and item name starts. |
| `HEADING_ROWS` | 1 | A heading is one row, with no blank row after its section's content. |
| `MESSAGE_GAP_ROWS` | 1 row; one prose line on the desktop | Between two blocks of a chat (`ChatLineCache::block_gap`), and between an author's name and tool rows (steps, diffs, a boot console) that open a message (`chat_lines/header.rs`, the doc's `Element::Space` after `Element::Header`). Tool rows are set off like a paragraph wherever they fall; text sits right under the name. |
| `IconSize::Small` | 2 columns; 16 px at the default font | Rows, headings, small buttons. `IconSize::pixels` is the desktop's `shapes::icon::cell_size`. |
| `IconSize::Large` | 4 columns, a blank on each side; 16 px with 1 px lines, smaller in a tight box | Bars and large buttons. `IconSize::pixels` is `shapes::icon::boxed_size`. |
| `ButtonSize::Small` | padding 1 column each side, one row | Buttons in a row or heading. |
| `ButtonSize::Large` | padding 2 columns each side, one row | Buttons in a bar, dialog or page header. |
| `ButtonSize::Square` | no padding; an `IconSize::Small` icon, `ICON_COLUMNS` by one row, square on the grid | Icon-only buttons such as the dock's. The desktop draws it as every icon button, the `icon_button_side` square. |
| `icon_button_side(cell_h)` | `round(cell_h * 14 / 9)`: 28 px at the default font, 6 px of fill each side of the icon | The square every icon button is in a front end that draws pixels: the window title bar's boxes (`tab_bar::box_height`), the panel bars' close, expand and `*` boxes and icon tabs (`chrome` `Row::height`), and every icon-only `Button` (`paint/brush/buttons.rs`), with an `IconSize::Large` icon (16 px) in the middle, no border and its hover fill rounded to `ICON_BUTTON_RADIUS`. From the font's cell, so a taller list row keeps it. A button with words lights as tall as this square, centred on the row the same way. |
| `ICON_BUTTON_RADIUS` | 3 px | The corner radius of every grid button's hover fill in a front end that draws pixels, icon-only or with words, and of the panel bars' icon boxes and the window title bar's icon boxes (its numbered tabs stay square). |
| `FOLD` / `FOLD_MOTION` | 150 ms on cubic ease-out | Every fold: a chevron turning and its list opening or closing, the same both ways, as a zui `Transition<f32>` on `FOLD_MOTION`. |
| `COPIED_FLASH` | 2 s | How long a copy button shows that it copied. |
| `JUMP_FLASH` | 2 × `FOLD` (300 ms): whole for one `FOLD`, then fading on the fold's curve (a zui `Flash`) | How long the message a HISTORY jump lands on flashes: the accent behind it with its text in dark ink (the `text_selection` colours), images left in theirs. A click while it flashes starts it over. A terminal shows it whole and clears it after this long. |

| Color role | Theme field | Used for |
|---|---|---|
| `heading_text` | `list_secondary`, content face | A heading's label, in capitals at item size. |
| `item_text` | `list_primary`, content face | An item's name or title. |
| `icon_color` | `muted` | A chevron, a button's icon at rest. |
| `button_text` | `muted`, no fill | A button at rest. |
| `button_hover` | `list_primary` on `surface_hover` | A button under the pointer. |
| `button_done` | `success` | A button that just worked, such as a copy button's check. |
| `attachment_token` | `success`, underlined as a chip | An attachment token in the chat input: an `[image N]` or `[file N]` whose attachment waits under it. A chip typed with nothing under it stays the text color. The desktop paints the colour the App hands it, on the chip shade. |
| `terminal_text` | `secondary`, terminal face | Identifiers in chat prose: agent codes and names, paths, branches, commit hashes, queue ids, PR numbers. No shade and no accent (the no-shade rule now covers identifiers only); `is_terminal_text` reads the mark. Also a merge run's supporting detail (verbs, versions, paths, times, flags) beside its `text` tier (`run_output::OutputLook`), and every header's far-right count or fact, `design::header_fact`: a list heading's count, a panel bar's info cell (`128 LINES`, `AGENT/ASK`); its title keeps its own look. |
| `inline_code` | `terminal_text` on `surface` | Backticked inline code in chat prose, on the code box's gray. The terminal fills its cells; the desktop chat draws a rounded box 4px above the code's capitals and 4px below its baseline at 14pt, 2px past each side, scaled with the font size (`theme::inline_code_box`), with message lines tall enough that boxes on adjacent lines stay a pixel apart (`theme::chat_line`, 20px at 14pt). This reverses the Dec 4 decision (86049b6599) to draw inline code with no shade, at the user's request. |
| `card_fill` | `surface` | A card's inside, a shade lighter than the chat: the plan card. |
| `card_hover` | `surface_hover` | A card's inside under the pointer, the fill a button lights with. |
| `card_border` | `faint` | A card's rounded border. |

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
  `fold_chevron` is its chevron for an item row that folds.
- **`list_row`** and friends (`list_row.rs`): every item row, with the
  icon column and name column above.
- **Led band** (`aura-ui-terminal` `App::shape_list_band`,
  `App::dock_band`): a list whose heading rows sit among items of
  another height, as QUEUE's day headings over its four-row entries
  (`renderer/channel_queue/drawn.rs`) and the queued-messages panel's
  header and `Show less` row (`renderer/queue_panel/`). Heads and items
  are one band whose heading rows are listed (`ListBand::heads`, one a
  `ListBand::single` row tall), so at a taller pitch a head stays a
  single-line row and the item after it starts at its bottom.
- **`IconView`** (`icon_view.rs`): an `Icon` at `IconSize::Small` or
  `Large`, padded to its columns, the hosted private-use character where
  the front end draws icons.
- **`Button`** (`button.rs`): an icon, a label, both, or a mark, at
  `ButtonSize::Small` or `Large`. It has rest, hover and done styles, and
  an optional content width so a button whose content changes keeps its
  width. `Button::square(icon)` is the square icon-only button
  (`ButtonSize::Square`): its text is the icon's `IconView` Small, the
  glyph and the blank cell the desktop draws it across, with no padding,
  and it lights with the same hover fill. The dock's icons are these.
  An icon-only button (`ButtonContent::Icon`, or a lone `Mark`), at any
  size, marks its cells through `Button::style` (`Button::mark`, an
  underline color no theme uses): its width and the column of its
  glyph. The desktop reads the mark (`icon_button_mark`) and draws the
  button as the `icon_button_side` square centred on its cells, filled
  only while lit with corners rounded to `ICON_BUTTON_RADIUS`, its icon in the middle in the cells' color; the
  renderer clears the marks for a terminal
  (`clear_button_marks`), which shows the cells. A button with words
  marks its cells too, in another green (`text_button_mark`): its width
  and the column of its first glyph. The desktop keeps its glyphs and,
  while it is lit, paints its hover fill under them as the icon square's
  height (`icon_button_side`) and corners (`ICON_BUTTON_RADIUS`), across
  its cells and past each side as far as a small icon button's square
  reaches past its three cells (`shapes::icon::text_button_box`, filled
  by `fill_button`, from `paint/brush/buttons.rs`), so `+N more`
  beside icon buttons lights the same. A caller that colors a button
  itself keeps the mark with `Button::marked`. An icon with words
  (`ButtonContent::IconLabel`) is set as a row sets its icon and name:
  the icon's `IconSize::Small` columns (`ICON_COLUMNS`), `ICON_GAP`, then
  the words, so the icon never touches its label in either front end.
  The gap is part of the button: its cells, hover fill, mark and click
  cover icon, gap and label alike. A lone `Mark` with words, such as
  `← QUEUE`, keeps one space, its mark being one cell of text.
- **`CopyButton`** (`copy_button.rs`): the standard copy button.
  `CopyVariant::Labeled` reads `⧉  Copy`, then `✓  Copied`, the icon
  column and `ICON_GAP` before the label. `IconOnly`
  reads `⧉`, then `✓`. The check is `Icon::Checkmark`, Carbon's
  `checkmark` where the front end draws icons and `✓` in a terminal.
  Both states take the same columns. The app side
  is `ui/aura-ui-terminal/src/app/copy_buttons.rs`: a panel records each
  button it draws (`App::add_copy_button`), a press on one is taken
  before anything else in the panel (`mouse.rs`, `press_panel`), the
  button shows the check at once, and the tick reverts it after
  `COPIED_FLASH`. A button something is drawn over is dropped, so a menu
  takes the click.
- **`PlanCard`** (`plan_card/`): a plan the agent wrote or is writing,
  shown in the chat in place of its `create_plan` step, as a block of
  its own. A small muted label, `Creating plan...` while the call runs
  (swept by the working line's shimmer) then `Created Plan`, over the
  plan's title in larger regular text, and `Icon::Submenu`'s chevron on
  the right, in a rounded card across the chat's column: `card_border`
  round `card_fill`, `card_hover` under the pointer with the chevron in
  `list_primary`, and a hand cursor on the desktop. `PlanCard::of` reads
  a step (a failed or denied call is no card, and stays a step);
  `lines` gives the terminal's four rows, `light` lights them. The
  desktop paints it from `Element::PlanCard`
  (`surface/aura-desktop/src/chat/plan_card/`), its label's glyphs
  tagged `Motion::Shimmer` while it is written, the chevron centred
  between label and title. A click on any of it opens the plan dialog
  (`Dialog::Plan`, `ChatAction::OpenPlan`). Open, it shows the plan's
  overview, then its to-dos a line under it as TASKS lists them: the
  shared to-do mark (`TaskMark`, `components/task_mark.rs`) for the
  status the call gave, and the words in `list_primary` wrapped beside
  it, every further line starting where the first line's words start.
  To-dos are grouped under a bold header per phase: a todo's explicit
  `phase` (a `create_plan` field), else a `Phase N:` prefix of its
  words (`plan_card/phases.rs`); a plan without phases lists them flat.
- **`WorkspaceBlock`** (`ui/aura-ui/src/workspace.rs`, drawn by
  `workspace_block_lines` in `components/workspace_block.rs`): where an
  agent works, as two rows. `Icon::Branch` and the repo (`owner/name`
  on GitHub, else the main checkout's folder name) with the branch
  muted under it; `Icon::Folder` and the folder, home shortened to `~`
  (`workspace::tilde`), with `Local` or `Cloud` muted under it. With no
  repo the branch takes the repo row's place; with no folder the row
  reads `No folder`. Icons sit in the `ICON_COLUMNS` column in
  `icon_color`, texts start after `ICON_GAP` in `list_primary`, notes
  start under the text, and anything too wide ends in `…`. The model
  (`WorkspaceView` on `AgentSummary::workspace`, `WorkspaceBlock::new`)
  is renderer-agnostic, so any place that shows a repo, branch and
  folder uses it; the desktop shows the terminal's cells with the icons
  drawn as Carbon outlines. The CHANNELS card of agents at work is its
  first user.
- **Hover card** (`aura-ui-terminal` `renderer/hover_card.rs`): the frame
  every card the pointer opens shares, so there is one: a rounded
  `card_border` round `card_fill`, a blank column inside each border,
  `MIN_WIDTH` to `MAX_WIDTH` columns, cleared over what is under it and
  moved left and up as far as it must to stay on screen (`place`). It is
  drawn after the panels and before the menus and modals, so they draw
  over it, and not at all while a modal is open. The CHANNELS card of
  agents at work and the MEMBERS card of a member use it; the desktop
  shows its cells over the chat.
- **Reply card** (`aura-ui-terminal` `renderer/reply_card/`): while the
  user writes a reply to a chat message (Reply in the chat's right-click
  menu, `app/reply/`), a part stacked under the chat body right above the
  input, or above the to-do drawer while it has rows. Inside the part's
  borders, a blank column in, is a card in the hover card's frame (the
  popup's edges in `card_border` round `card_fill`, hosted edges where
  the front end draws them): `↩ Replying to` in `muted` and the author
  in bold `text`, the small close button (`Icon::Close`, lit under the
  pointer) at the end of the line, which cancels the reply, then the
  quote's first words in `muted`, cut with `…`. A zui tree (`view.rs`,
  `style.rs`) painted by the cell painter. The message sent carries the
  quote as markdown at its start (`aura_ui::reply`, whose doc gives the
  format the agent reads); the chat folds it to one quoted line,
  `↩ **author** · first words` (`chat_lines/reply_quote.rs`), in the
  grid and in the desktop's doc alike.
- **`MemberCard`** (`ui/aura-ui/src/member_card/`, drawn by
  `renderer/member_card.rs`): what a channel member is doing. Its code
  in `muted` and its permanent agent (else its name) in `text`; its task
  title whole, wrapped onto as many rows as it takes and never cut, in
  bold `text` (after a `✓`, `DONE_MARK`, in a completed todo's
  `marker_color` once the member reported it finished, its later rows
  hanging under the title's first word) with what was asked in
  `list_secondary` under it, at most 4 rows ending in `…`; `Todos · 1 of 3 done` in `muted` with each todo's
  marker in its state's color (`plans::marker`, `marker_color`) and its
  text in `todo_style`, at most `MAX_TODOS` and a muted `+N more`; then
  how many messages wait in its queue. A blank row parts each section.
  Its prose (the title, the description and each todo's text) is on the
  content face (`chat_content`, `list_secondary`), so the desktop sets
  it in the proportional face; its data (the code and kind, the
  `Todos ·` and queue lines, the markers, the placeholders and the
  facts) stays on the terminal face, so the facts' columns line up.
  With nothing to show it says `No task`, `No todos` and `Nothing
  queued`, in `muted`. The task comes from the member's row
  (`MemberTaskView` on `AgentSummary::task`), its title by the one rule
  the row's second line follows too (`member_card::shown_title`, and
  `shown_label` for the row's `✓ Footer`): the task handed to it, else
  the member's title, else its subtask. The todos and queue come from
  the HUD the UI keeps per agent. After a blank row the facts of its
  session and workspace (`MemberCard::facts`, `member_card/usage.rs`),
  one a line, the label in `muted` padded to `FACT_LABEL_COLUMNS` and
  the value in `text`: `Model` (`Models` for several) with the models
  its session's calls went to, `Tokens` (`12.4k in · 3.1k out`) and
  `Cache` (`1.2M read · 84.0k write`) by `format_tokens`, `Cost` as
  `SessionStats::cost_label` writes it, `Session` with how long its
  session has run (`format_duration`, `1h 12m`), then `Repo` and
  `Branch` from `AgentSummary::workspace`. The usage is the HUD's
  (`MemberUsage`, from `SessionStats` and the session's start that
  `SessionTotals::started_ms` carries), sent for every member at rest
  at startup and after each turn. Unknown values say so in `muted`: one
  `No model calls yet` for the usage lines, `Not priced` for the cost,
  one `No repo or branch` for both; a value alone unknown leaves its
  line out. The branch is text, not a link, since the card closes as
  the pointer leaves the code.
- **`Modal`** (`modal/`): every dialog, over the emptied screen
  (`backdrop`, a box in the background colour): a framed box in the
  middle, its title from the left end of the top border and its meta
  at the right end (`zui_look::frame::draw_titled`), its lines, its
  status under them, and a scrollbar on its right border beside a
  scrolled list (`Modal::scroll`). The `/` and `@` menus are a box of
  the same border (`draw_popup_menu`), their key hint at the right end
  of the bottom border.
- **Popup card** (`popup.rs`): the frame every card that opens over the
  screen shares (`render_popup`, `render_popup_scrolled`): `card_border`
  round `card_fill`, a blank column inside each side, the rounded box
  characters in a terminal and the edges' private-use characters where
  the front end draws them. A card with more lines than rows shows the
  scrollbar's thumb in the blank column inside its right border.
- **Scrollbar** (`scrollbar.rs`): every scrollbar, a panel's, a popup
  card's and a dialog's. The thumb is a heavy line as long as the share
  of the list that shows (`thumb`, never shorter than a row), over a
  light track where the owner wants one, both display list lines
  merged into the column's border; each owner gives its colours
  (`ScrollbarLook`).
- **`Modal::closable`** (`modal/`): a close button on a dialog's top
  border, a small icon `Button` of `Icon::Close` one column in from the
  corner, `button_hover` while the pointer is on it. `ModalArea::close`
  says where it went; a press on it closes the dialog as Esc does. The
  plan dialog and the image viewer have one. A dialog with a meta (the
  viewer's `n of N`) ends it a rule before the button.
- **Context menu** (`components/menu/`): every right-click menu, and
  any menu opened from a row, through one self-contained component.
  It is drawn as the popup card is (`popup::draw_card`: a 1 px border
  with 3 px rounded corners where the front end draws shapes, the
  rounded box characters in a terminal), its rows through zui's line
  bridge; `look.rs` holds its fill and the highlight in the card's
  hover fill, laid full bleed over the frame's sides
  (`cell_lines::ground`). `layout.rs` places it (`place_menu`,
  `place_submenu`, and `place_hosted_menu` where the front end paints a
  card taller than its cells, `card_rows` tall), lays its width out
  through zui (the kit's `menu` rule and `size.menu-min-width`), and
  finds the row under the pointer (`row_at`, which counts the frame's
  side cells as the row's). On the desktop the card is painted by the
  pixel (`surface/aura-desktop/src/paint/menu_card.rs`), its border,
  fill and lit band as zui display list boxes: items
  `HOSTED_ROW_PITCH` cells tall with their words in the middle, and
  `HOSTED_PAD` of a cell blank above the first and below the last; the
  pointer over the card is mapped back to the cells the terminal UI
  hit-tests. Pixel goldens (`menu-rest`, `menu-submenu`,
  `menu-disabled`) pin the card. A disabled item reads in `faint` and is never lit.
  `look.rs` also holds the sizing: `PAD` (2 columns of blank each side
  of a row's words), `MARK_GAP` (at least 4 columns between a label and
  the submenu mark) and `MIN_WIDTH` (at least 24 columns inside the
  frame), with `TIGHT_PAD` and `TIGHT_MARK_GAP` (1 each) for a screen
  too narrow for them. `fit.rs` lays each row into the columns the menu
  really got: the comfortable spacing when its widest row fits, else the
  tight one, and only then a label cut with `…`. Labels never end in
  `…` themselves, so the mark always means a cut.
- **Dropdown** (`components::Dropdown`, `components/menu/dropdown.rs`):
  the menu a button opens to pick one of a few choices. It is the
  standard menu, one row a choice, the current one with `  current`
  beside its label and highlighted; it opens from the button's first
  cell (`Dropdown::anchor`), below it or above when there is no room,
  as in the footer. `Dropdown::pick` gives the choice to switch to, and
  nothing for the current one, which only closes the menu. The app side
  is `ui/aura-ui-terminal/src/app/dropdown.rs`: `App::open_dropdown`
  opens one through the app's one context menu, so it closes on a pick,
  Escape, any other key or a press outside as every menu does, and a
  pick runs `App::run_dropdown` for its `DropdownKind`. A new dropdown
  adds a kind and its arm there. The footer's approval level is the
  first.
- **Image viewer** (`ui/aura-ui-terminal/src/app/images/viewer.rs`,
  `renderer/modals/image.rs`; the desktop's `surface/aura-desktop/src/viewer/`):
  `Dialog::Image`, one image of the chat. Left and Right step, Home and
  End jump, Esc, `q` or a press off it close it, `o` opens a copy in the
  system's viewer. The terminal shows it in a `Modal` as wide and tall
  as the screen's margins allow: the top border has the image's name,
  `n of N` and the close button; the bottom border has `‹`, the type and
  size, and `›`, the arrows lone-mark small buttons; the image is cells,
  or Kitty pixels over them. With the chat hosted the App draws nothing
  of it on the grid and hands the image over with the whole screen
  (`App::hosted_image`), and the desktop shows it as a **lightbox**
  (`viewer/lightbox/`, a zui component: its logic in `mod.rs`, its
  nodes in `view.rs`, its rules in `style.rs`): the whole window, tab bar included, under
  black at 72%, the image as large as the window less two rows on each
  side allows, its shape kept and never enlarged, centered, and one
  `muted` line under it: name, `n of N`, type and size. It fades in and
  out on `FOLD_MOTION`, backdrop and image together, as the overview
  does. The lightbox takes the pointer: the arrow cursor, the wheel
  does nothing, a press on the image nothing, a press anywhere else
  closes it (`App::close_image_viewer`). The original is painted at the
  screen's pixels as one `Fill::Picture` quad from a texture of its own
  (`scene::Picture`, `gpu/picture.rs`), as the atlas is too narrow for
  it. A step to another image keeps the image on screen, caption and
  all, until the next one's picture is made, and the last three are
  kept so a step back is instant; only a picture not made 300 ms after
  the step (`LOADING_DELAY`) shows the `muted` image icon, and an image
  that can't be read shows it `faint` at once. Quick steps land on the
  last image picked, never one stepped past.
- **Image thumbnail** (`surface/aura-desktop/src/chat/attach/`): an
  image under a sent message is its own shape, at most 6 rows tall and
  twice that wide (and the text's width), never enlarged, sized from
  its header before it is decoded. No fill behind it: a 1 px `faint`
  border hugs the pixels drawn. Under the pointer the border turns
  `muted`, a veil of the text colour at 10% lies over the image and the
  cursor is the hand; a click opens it in the viewer and starts no
  selection. Until its pixels come it shows the border and the image
  icon. A file stays a `card_fill` card.
- **Tabs**: `ui/aura-ui-terminal/src/renderer/tabs/` in the terminal UI
  and `surface/aura-desktop/src/chrome/tabs/` in the desktop. Every
  tabbed panel bar draws its tabs with these. A tab is exactly as tall as
  the icon buttons in its bar: in the desktop every labelled tab box, icon
  tab and `*`, `⤢` or `✕` box in a bar is one `Row::height`, the
  `icon_button_side` square, on one top edge
  (`chrome/tests/side_bar.rs`). The terminal draws in whole cells, so the
  closest match there is the same match: tabs and icons all sit on the
  bar's one label row between the same frame lines
  (`renderer/header/tests/side_bar.rs`). The side panel's bar labels
  FILES, REPO, TRACE and TASKS in full and draws PROCESSES as an icon tab
  (`Icon::Activity`) so they fit; see the STYLEGUIDE's side panel bar for
  why that tab, and for the 42-column right column the desktop opens. An
  open workflow's bar is the same component with its own tabs,
  `WorkflowTab` (HISTORY, NODE), handed to the desktop as
  `PaneTab::Workflow`.
- **Workflow panel** (`aura-ui-terminal` `renderer/workflow_panel/`,
  `app/workflow/panel.rs`): the right column while a workflow (the
  FLOWS app's) is open,
  built only from the components above. HISTORY's runs are `ListItem`s
  of two rows (`Body::items`, `RUN_ROWS`), a run's detail and NODE are
  `Info` documents (`side_panel().list_headings()`), the back button is
  a small `Button` with `Icon::Back`, and the empty states are
  `render_empty`. Every icon is the kit's: a run's or a step's outcome is
  `RunStatus::icon` in `RunStatus::color`, as the canvas draws it
  (`Icon::Succeeded`, `Failed`, `InProgress`, `Pending` or `Idle`). NODE's
  editable settings are `Info::link_fact` links that ask on the input
  line.
- **Desktop overview** (`surface/aura-desktop/src/shell/overview/`): the
  title bar's box left of `+` (an `icon_button_side` square, a grid of
  four outlined squares, `selection` fill while open) zooms the window
  out to a row of every desktop's thumbnail, the front one outlined in
  `accent`, on a backdrop of `bg` toward `selection`. It opens, closes
  and glides on `FOLD_MOTION`. See `docs/desktop-overview.md`.
- **Fold motion**: one component owns it. The collapsibles say what
  they are as they draw (`aura-ui-terminal` `app/fold_controls.rs`):
  every foldable `ListHeading`, every item row with the fold chevron,
  every heading item (a PROJECTS project, open under the open folder)
  and every item with a `▸`/`▾` badge (a benchmark) that a side-panel
  list draws through `Body::draw_rows`, each clicked anywhere on its
  lines, and every
  drawer header drawn with `list_drawer::Header::draw` (the to-do
  drawer and the queued-messages panel, with its `Show less` row), are
  recorded as a `FoldControl` with how far they are open (`FoldExtent`:
  folded, open, expanded, maximized). The desktop
  (`surface/aura-desktop/src/shell/pointer/turn.rs` and `fold/`) starts
  the one motion, a zui `Transition` on `FOLD_MOTION` (`FOLD` on cubic ease-out, the
  same opening and closing), whenever a click
  changes a control's extent, whatever its chevron did, and the rows
  move from where the frame before the click painted them
  (`paint/fold/`), so a list whose rows change height with it moves
  too. A new collapsible drawn with these components animates with no
  work of its own. A chevron that flips on a row no component records
  still starts it. `shell/pointer/tests/fold_motion.rs` checks the
  painted pixels for MEMBERS' ACTIVE, ARCHIVED and its days, INFO's
  sections, an agent row with subagents, and every button of the
  to-do drawer and the queue panel; `fold_samples.rs` a project, a
  CHANNELS group, a HISTORY day, a benchmark, a LOG panel, an INBOX
  message and a Time row, both ways. A fold done from the keyboard or a
  menu switches at once. Every collapsible, how it moves and whether it
  animated before is listed in `ui/aura-ui-terminal/COLLAPSIBLES.md`.
- **Input slide**: the chat panel switching between CHAT and a tab that
  keeps the input box away (`ChatTab::minimizes_input`: TERMINAL, and a
  channel's SWARM), in an agent's chat, a channel's or a member's, and a
  programmed agent's panel (the merge runner's, the supervisor's,
  `App::programmed_panel_open`) opening over the chat or closing, Esc or
  another agent on screen included. The
  terminal UI records where the input box sits in the Chat column
  (`aura-ui-terminal` `app/input_slot.rs`, `InputSlot`: the column, the
  body's first row, the rule `├──┤` on the box's top, `None` on
  TERMINAL and SWARM, and the bottom row `└──┘`) and switches at once. The
  desktop (`surface/aura-desktop/src/shell/input_slide.rs` and
  `paint/input_slide.rs`) runs a zui `Transition` on `FOLD_MOTION` (`FOLD`, eased
  on cubic ease-out, the same both ways) over the quads it painted: the
  rule and the box's rows slide down behind the bottom border, the
  rule landing on its line, and the body and the sections above move
  with the rule so nothing between them is left blank; going back they
  rise into place. The bottom row, the footer, the title bar and the
  side borders stay put. `shell/pointer/tests/input_slide.rs` checks
  the rule's pixel row at the switch, a third of the way and at rest,
  both ways, in an agent's chat and a channel's, to SWARM and back, and
  for the merge runner's and the supervisor's panels.
- **Attached strip slide**: the ATTACHED strip, the images and files
  waiting in the input over the bottom of the chat, slides up out of the
  input box's rule as the first attachment comes (a paste, a drop, the
  `+`, `/attach`) and back down behind it as the last one goes (removed,
  or sent with the message), in an agent's chat, a channel's or a
  member's. The terminal UI records the strip's box
  (`aura-ui-terminal` `App::attached_strip`, its bottom row the rule it
  sits on) and switches at once. The desktop
  (`surface/aura-desktop/src/shell/strip_slide.rs` and
  `paint/strip_slide.rs`) runs a zui `Transition` on `FOLD_MOTION` (`FOLD`, eased
  on cubic ease-out, the same both ways) over the quads it painted: the
  strip's rows move down with a line between their top and the rule's
  stroke and are cut there, and the chat under the strip stays put,
  shown above the line. A frame draws the strip or the chat under it, so
  the other is kept from the last frame that drew it. The rule, the
  input box and the side borders stay put. The strip coming while it
  goes, or going while it comes, turns round from where it is drawn.
  Another window tab, agent or channel, a CHAT/TERMINAL switch, a
  resize, a view over the chat hiding or showing it while attachments
  wait, or the strip changing size while it moves show the new layout
  at once. `paint/strip_slide_tests.rs` checks the quads at rest, a
  third of the way and slid away; `shell/pointer/tests/strip_slide.rs`
  the strip's top border's pixel row as it comes and goes in an agent's
  chat, a channel's and a member's, turning round part way, and the
  cases that show at once.
- **Canvas**: every pannable, zoomable canvas of cells in the chat
  panel is one component in two halves. The app half is
  `aura-ui-terminal` `canvas/viewport.rs` (`Viewport`): the pan, the
  zoom between `MIN_ZOOM` and `MAX_ZOOM`, the cells it was drawn in
  (`CanvasView`, `canvas_at`), whether the front end hosts it, the
  clip of cells no overlay covers (`mark_hosted`, then `take_marks`)
  and the drag that pans it. A tab's state holds one; the GRAPH tab's
  `FlowState` does, and adds following the selection and the minimap.
  The front end reaches whichever canvas is in front through
  `App::hosted_canvas`, `pan_canvas`, `zoom_canvas`, `click_canvas_at`
  and `hover_canvas_at` (`app/hosted_canvas.rs`), never through the
  tab. The desktop half is `surface/aura-desktop/src/canvas/pen.rs`
  (`CanvasPen`): canvas cells to pixels at the pan and zoom, which
  cells are `shown`, the line width, text at half-pixel sizes and as
  bars below `GREEK_BELOW`, the fold marker, the framed box (`frame`),
  wire stretches (`run`, `rise`), `fit`, and `clip_into` to cut what
  was drawn to the clip. The graph's own pen wraps it and draws only
  the flow's names, wires and cards; `shell/snapshot/graph_pinned.rs`
  pins a hash of the graph's quads so the graph draws exactly as
  before. The workflow editor's canvas (`canvas::View`) is a separate
  editor with node dragging and keeps its own view.
- **Workflow canvas** (`aura-ui-terminal` `canvas/`, `app/workflow/`,
  `renderer/workflow_run_bar.rs`; desktop `canvas/workflow/`): the
  workflow editor's nodes, pins, wires, menus and run bar, built from the
  shared parts rather than drawn its own way.
  - A node is a card: `card_fill` inside a border of one line
    (`shapes::icon::line_width`, a pixel at the default font, at every
    zoom) in `card_border`, `muted` under the pointer and the accent
    when selected. The ignition is an ordinary card marked by its icon.
  - Every mark is a kit icon, stamped by the desktop and written as its
    fallback in a terminal: `Icon::Ignition` and `Icon::Agent` for the
    node, `Icon::Cloud` or `Icon::Laptop` for where it runs, its run
    status (`RunStatus::icon`: `Pending`, `InProgress`, `Succeeded`,
    `Failed`, `Idle`), `Icon::Pin` for its pins and `Icon::WireEnd` for
    a wire's head. No glyph, emoji or hand-drawn shape stands in for one.
  - A node has an out-pin on its right border's middle row and, but for
    the ignition, an in-pin on its left. A wire is dragged from an
    out-pin, in the accent, and is made only on a release over an in-pin
    the graph takes (it snaps to it on the way); any other drop does
    nothing and says nothing.
  - A right click opens the app's one context menu (`MenuTarget::Canvas`,
    `CanvasNode`, `CanvasEdge`, `app/workflow/menu.rs`): "Add agent"
    with a submenu of agents on the empty canvas, Edit, Duplicate,
    Disconnect and Delete on a node (greyed where they don't apply),
    Delete on a wire.
  - The run bar is the right end of the canvas's top row: the newest
    run's status as an `IconView` and a word in its color, then a Small
    `Button` (`IconLabel(Play, "Run")`, or `Stop` while a run goes). It
    is drawn on the background, so the desktop leaves its cells to the
    grid and it sits over the canvas as the menus do.
- **Message row** (`aura-ui-terminal` `renderer/chat_lines/senders.rs`,
  `header.rs`, `chat_panel/avatars.rs`; desktop `chat/header.rs`):
  the row every group of chat messages from one author opens with, in
  both UIs. An avatar sits in the gutter left of the chat's text column
  (`view::chat::AVATAR_GUTTER`, 6 columns), top-aligned with a header
  line: the author's name in `text`, a blank, then the time in
  `secondary`. The message sits under the name at its left edge, never
  under the avatar. Text starts on the line right under the name; tool
  rows (a group of steps, a step, a diff, a boot console) start
  `MESSAGE_GAP_ROWS` under it, as far as they sit from text, their
  chevron at the text's left edge. The avatar is: in the terminal 4
  columns by 2 rows, on the desktop
  a square two prose lines on a side (36 px at 14 pt) with a 1 px
  `faint` border. The author can be anyone: the user, the chat's
  agent or coordinator, or any member posting in the channel, by
  code or name. A member with no profile picture gets a **rule
  trace** there (`aura_ui::avatar`): a one-row cellular
  automaton run from a hash of their code, on an 8 by 8 grid of bits in
  the five chat grays, the human's tile inverted and mirror-symmetric.
  The generator, its size ladder (8 by 8 from 28 px, pooled 4 by 4
  below, `▀` half blocks in the terminal) and the quads to draw it are
  in [generative-avatars.md](generative-avatars.md); the sample sheet
  is `docs/avatars/sheet.svg`.
  The name, and the avatar beside it, are a link to the author's chat
  when the app can open that agent (`AgentCodes::sender_id`: its code,
  a reply's `↩` left out, else a code or name only it has). The name
  stays `text` at rest and is underlined under the pointer, in the
  terminal by the chat's link underline and on the desktop in the
  name's own color with a hand cursor; the pointer on the avatar
  underlines the name too. A click on either opens the agent as its
  MEMBERS row does (`App::open_agent_link`). The user's name and a
  label no one agent has (`Inbox`, a name two agents share) stay plain,
  and a drag over the message's text still selects it.

- **Notice line** (`aura-ui` `notice/line.rs`; `aura-ui-terminal`
  `renderer/markdown/notice.rs`, `view::chat::NoticeView`; desktop
  `chat/notice.rs`): every message the harness puts in a chat that is
  not an error, and each line a notice that started a turn reads as
  (`aura_ui::notice::readable`), in both UIs. There is no `* ` before
  it.
  - A known kind leads with its label in `secondary`: `Merge queue`,
    `Local git`, `Sign-in` (`NoticeKind`), read from the text's prefix
    (`Merge queue: `), which leaves the text. Then two blanks and the
    words in `muted`. Any other notice (a policy line, a warning, a
    success) has no label and starts at the text's left edge.
  - Its facts are `terminal_text`: queue ids (`q1077`), PR numbers
    (`#575`), agent codes (`RUS409`), branches and paths (`aura/x`,
    `/home/n3o/code`) and commit hashes (`35407dd5`) (`line::facts`),
    never a word inside a web address.
  - A web address is a link in `muted`. One over 48 characters shows as
    its host and path, cut to 40 and ended with `…`
    (`claude.ai/oauth/authorize…`, `line::short_url`); a click opens the
    whole address and a right click copies it whole (on the desktop the
    chat menu's Copy, with nothing selected).
  - A message of several lines is one notice: its first line carries
    the label, and its later lines and every wrapped row hang under the
    first line's words. A `- ` line is an item, `• `. Blank lines go.
  - Copied, a notice reads as it was sent: `Merge queue: q1 landed …`.
  - It is shown once. A notice with a prompt posts its line only when it
    goes into the running turn; one that starts or waits for a turn
    shows as that turn's prompt. The chat drops a notice line that
    repeats the one before it or that the harness prompt after its run
    of notices shows again (`timeline::without_echoes`), for chats saved
    before.

- **Inbox row** (`aura-ui` `inbox/parts.rs`; `aura-ui-terminal`
  `renderer/chat_lines/inbox.rs` and `doc/inbox.rs`, the doc's
  `Element::Inbox`; desktop `chat/inbox/`): a message another agent sent
  through the inbox (a reply, an assignment or a message), under its
  sender's **Message row** header. One headline, the same in both UIs:
  the fold chevron (`IconView::chevron`, `icon_color`; Carbon's
  `FoldClosed`/`FoldOpen` on the desktop), the sender's code as
  `terminal_text`, the verb and colon in `muted` (` replied: `,
  ` assigned: `, ` wrote: `), then the subject in `text`. It wraps
  under its first word, never cut with `…`. A click on any row of it
  opens or closes the message (the desktop on the one fold motion);
  open, the chevron points down and the body follows as the agent's
  text (markdown, code, links), without the header and naming line
  written for the model and without its `<task_report/>` lines. It is
  never drawn as the user's message. A first line that names no sender
  is the headline whole, in `text`.

  ```text
  ▸ ENG19 replied: Check the Vercel deploy after the website moved to
    apps/web and the old Next config was dropped
  ```

- **Swarm view** (`aura-ui-terminal` `app/swarm/`, `renderer/swarm/`):
  the chat panel's SWARM tab, a live tree of an open channel drawn with
  the shared list rows, so the desktop paints it from its pane view as
  it paints MEMBERS and a terminal shows the same rows. `tree.rs`
  builds it from what the app already keeps live: the channel's members
  (nested by who started them, a `lead` member's children being its
  members and any other member's its subagents), each member's task,
  its factory stage (`AgentSummary::factory`, filled by the hub's
  channels list), its todos and queue (`App::hud_of`) and the merge
  queue (`merge.rs`). `rows.rs` flattens it with what the user folded.
  A strip above it (`renderer/swarm/strip.rs`, the tabs component)
  switches between this list and a graph (`app/swarm/graph/`,
  `renderer/swarm/graph.rs`): a box a machine (this computer, each cloud
  machine) with its agents' slots, wired from the machines of
  coordinators and leads to those of the members they run, then the
  stops their work passes on the way to the target branch (each
  agent's branch with its queue entry, the queue's tree of checks, its
  runner, the target), drawn into the grid on a canvas of cells that
  pans; the desktop paints its box characters as shapes.

  ```text
   ◐  #zode  Zode website
      1 working · 5 idle · 1 held · 1 testing
   ▾  coordinator                                    CO
      Idle
      ├▾  lead                                       LE
      │   Idle
      │   ├⠼  rust-engineer                          R1
      │   │   Footer · building 2/5 · testing build 75% · 1 queued
      │   └▸  1 finished
      └●  rust-engineer                              R3
          Waiting for sign-in · account unknown
   ▸  ARCHIVED                                        2
  ```

  The channel's row, `#slug` and its title, sums up its agents
  (`N working · N idle · N held · N failed`) and its queue
  (`N testing · N queued`, `main broken` and `queue held` in red), in
  `muted`. Each agent takes two rows under the guides from what started
  it (`tree_guides`): its icon, the spinner while it works or starts, a
  red dot once it failed, the fold chevron over its children, else a
  dot (`warning` while held, `Ok` once done, `Off` archived); the
  permanent agent it is an instance of, its cloud and its code at the
  right as MEMBERS has them. The second row is its task, its stage and
  progress (`building 3/5`), its merge (`testing build 42%`,
  `queued #2`, `parked`, `landed`, `merge failed`) and `N queued`,
  joined by ` · ` in `muted`; a failed, held, starting or waiting agent
  shows MEMBERS' status line in its color instead. A click on a row
  opens that agent's chat as MEMBERS does (the channel's and the
  coordinator's rows the channel's chat); a click on the icon column of
  an agent with children, on `N finished` or on ARCHIVED folds or opens
  it. The wheel scrolls rows. While a merge under test is on screen the
  tab is drawn again every 2 s (`TESTING_REDRAW`) so its percent moves.
- **`ReleaseFeed`** (`components/release_feed/`): the Dev app's
  Features page, the release feed (`docs/release-feed.md`). A zui
  component laid out as a zui kit folder (`mod.rs` props and update,
  `view.rs` its nodes, `style.rs` its `release-*` rules over zui
  tokens only), drawn in the terminal's cells by the cell painter and so
  in the window too (`renderer/shell/features.rs`, as an integration's
  page is drawn).

  ```text
   feature   The Dev app shows what shipped                Jun 19, 2025
             A new app left of Settings lists every change that
             landed, newest first, each tagged by its kind.
             PR #304 · f00d123 · desktop

   bug fix   Scroll keeps its place in long chats          Jun 18, 2025
  ```

  Each entry is a card with the row inset (`SPACE_S`) each side and a
  blank row (`SIZE_ROW`) after it: its **tag**, the title in bold and
  the date in `COLOR_TEXT_FAINT` at the right end; the summary in
  `COLOR_TEXT_MUTED`, wrapped under the title; the meta line (PR, the
  merge commit's first seven characters, the area) in
  `COLOR_TEXT_FAINT`. The tag (`release-tag`) is the kind's label in its
  tone's colour, every tag `TAG_COLUMNS` (9) wide, so titles, summaries
  and meta lines start in one column: `feature` the accent, `bug fix` the
  failure colour, `perf` the warning colour, and `refactor`, `docs`,
  `tests` and `chore` muted. An entry under the pointer takes
  `COLOR_SURFACE` and the picked one `COLOR_SURFACE_HOVER`, the card
  shades, not the list selection's white, which the tags' colours would
  not read on. The title is cut with `…` to leave the date its room. The
  loading, empty and failed bodies are one line each (`release-note`),
  failed in the failure colour; under the entries the same line says an
  older page is loading or failed.

  Dev (RUS568) is the dock's fourth app, just left of Settings, its
  icon Carbon's `code` (`Icon::Code`, `λ` in a terminal without the
  icon font), Alt+Shift+D or `/dev`. Its left panel lists one area,
  Features, whose page is this component rather than page rows: Enter
  moves into the feed, the arrows, Page Up/Down, Home and End pick an
  entry, Enter or `c` copies its merge commit, `r` reads the feed
  again, a click picks an entry and the wheel moves the pick.

- **`Billing`** (`components/billing/`): Profile › Billing
  (`docs/billing.md`). A zui component laid out as a zui kit folder
  (`mod.rs` props, `view.rs` its nodes, `style.rs` its `billing-*` rules
  over zui tokens only), drawn in the terminal's cells by the cell
  painter and so in the window too (`renderer/shell/billing.rs`).

  ```text
   CREDITS
   Balance            1,234,567 credits  $12,345.67
   Used this period   250 credits        $2.50 since Jun 15, 2025

   PLAN
   Pro                active
   Period             Jun 15, 2025 – Jul 15, 2025

   HISTORY 2
   Jun 20, 2025 usage       claude-sonnet-5-5           −250  1,234,567

   PAYMENTS
   Jun 15, 2025     $20.00 paid        Pro plan
  ```

  Four sections, each under zui's kit `ListHeading` (History with its
  count), a blank row (`SIZE_ROW`) between them and every row inset
  `SPACE_S` each side with a column between its cells. A fact is its
  label in `COLOR_TEXT_MUTED`, `LABEL_COLUMNS` (18) wide so the values
  line up, its value in its tone and an optional detail muted. History
  rows are date (`COLOR_TEXT_FAINT`), kind, description, the signed
  amount right-aligned (credits in take `COLOR_SUCCESS`) and the
  balance after, muted; payment rows the date, the amount, the status in
  its tone and what it paid for. Tones are `plain`, `muted`, `success`
  (active, paid), `warning` (cancelled, not paid) and `error` (past due,
  an empty balance, a failed read). The host cuts and pads nothing: the
  view pads each column and cuts with `…`, so no row runs past the
  page. Loading, signed out and failed are one muted line each (failed
  in `COLOR_ERROR`, then `Press r to try again.`); empty history and
  payments say so in their sections, and a free account's plan reads
  `No subscription: free plan, N credits each month.` Under the plan's
  facts and note are its actions (`PlanActions`, keyed
  `billing/plan/actions`):

  ```text
   PLAN
   Mortal (free)
   No subscription: free plan, 2,500 credits each month.
   Pro                $20 a month        5,000 credits       Subscribe
   Crusader           $60 a month        12,000 credits      Subscribe
   Sage               $200 a month       40,000 credits      Subscribe
   Opening Stripe Checkout for Crusader…

   PLAN
   Pro                active
   Cancel your Pro plan? It stays on until Jul 15, 2025, then does not
   renew. Nothing is charged.
   Keep plan   Cancel plan
  ```

  An offer row per paid plan is its name in the label column (plain),
  its price (`VALUE_COLUMNS`), its credits muted and a button; the texts
  are cut so the button stays on the page. Then an optional question in
  the text colour, an optional row of buttons (`billing-buttons`, no
  inset of its own: each button's `SPACE_S` padding puts its words where
  a row's text starts, `SPACE_S` between buttons) and an optional status
  line in its tone: pending muted, an opened Stripe page plain, done
  `success`, not yet `warning`, failed `error`. Every button is the zui kit's
  `Button` (`ButtonSize::Small`), keyed `action_key(i)` with offers
  numbered first: the one picked with the keys is `Selected` (the
  accent), the one under the pointer `Hover` (the hover fill), a
  disabled one faint and pressing nothing. A press on an enabled one is
  `BillingMessage::Pressed(i)`; the terminal hands each button's cells
  to the shell as the page's targets.

## Decisions
- A channel's agents at work are counted at the right end of its
  CHANNELS row, ` N ` as a row's time is, only while N is above 0. A
  member counts by the rule the row's spinner follows
  (`App::agent_thinking`); programmed rows (merge runner, supervisor)
  never count, archived members are not listed. The pointer on the
  count (`HoverTarget::ChannelActive`) lights the row as the pointer on
  the slug does and opens a card right of it, its top on the row, kept
  on screen: a rounded `card_border` round `card_fill`, one entry per
  agent (its code muted, then its task title, then its
  `WorkspaceBlock`), a blank row between entries and a muted `+N more`
  for entries with no room. It closes when the pointer leaves the count
  or the window, the count drops to 0, or a modal opens; menus and
  modals draw over it. Decided by the coordinator (COO2): the
  repo/branch and folder block is a reusable component of the shared UI
  crates, not drawn by the card itself.
- The branch icon is Carbon's `branch` (`Icon::Branch`, `⎇` in a
  terminal), appended to `Icon::ALL` so no codepoint moves. The hub
  reads a local member's repo, branch and origin from git's own files
  (no git process), and a cloud member's from what the cloud hub keeps
  of it, showing the project's folder here.
- A channel member's code in MEMBERS (`HoverTarget::ChannelMemberCode`,
  only the code's cells at the right end of its first row,
  `AgentRowEnd::code_columns`) opens its `MemberCard` and is underlined
  by `link_style` in its own gray while the pointer is on it
  (`AgentRowEnd::code_spans`), as an agent code in the chat is. The
  card's right edge is a column left of the panel's rows and its top on
  the member's row, kept on screen; the rest of the row, its name
  included, is the row's target, and both light the row. Only listed
  members have one: not the section headings, archived members or
  programmed rows. It closes when the pointer leaves the code or the
  window, the member leaves the list or scrolls off, or a modal opens.
  Only the channel's MEMBERS tab has it;
  the Kernel panel's MEMBERS is left as it is. The task is the
  assignment the member owes a report for (the one a turn took up, else
  its oldest not taken back), its subject and its text cut to 600
  characters, kept with what it owes across restarts. The todos and
  queue are the ones each agent's chat keeps, sent as they change; at
  startup every channel member at rest but the one on screen is sent
  the list its open session or its current checkpoint keeps (the
  startup step `MemberTodos`, `event_loop/member_todos.rs`), so its card
  shows it straight after a restart.
- Once a member reports its assignment finished, its row and its card
  both keep that task, marked done: `✓ Footer` on the row's second line,
  the card's title after a green `✓`, its description kept. New work
  shows over it, unmarked; a report of work that stopped drops it, and
  both fall back to the member's title. Decided by RUS440 for COO2's
  "make the card and the row agree": keeping beats clearing, as the row
  has always told what a member last did, an idle member's row would
  otherwise only say `Idle`, and the title is also the chat's name in
  every list. The app keeps each member's last finished assignment
  (`Inbox::finished_tasks`) with the inbox across restarts.
- A plan the agent writes shows as a plan card, not as a `create_plan`
  step in its group of steps, and nothing else says planning started:
  the software factory's "Planning first" note is gone. The label keeps
  the user's wording, `Creating plan...` with three dots, though the
  working line ends in `…`.
- What a terminal cannot do the card does the nearest way: a box of
  rounded line characters for the rounded card, the chevron at the end
  of the title's row rather than centred between two rows, the shimmer
  cell by cell, and the plan dialog drawn on the grid as every dialog
  is (on the desktop too, over the native chat).
- The plan dialog reads the saved plan file when this computer has it
  inside the sandbox, so its to-dos stand as they do now; otherwise (a
  cloud agent's plan, or one still being written) it reads the
  `create_plan` call's arguments (`PlanDoc::from_call`), and reads again
  when the call changes while it is open. It scrolls as help does, and
  closes on Esc or any other key, a press off its box, or its close
  button.
- An avatar with no profile picture is a rule trace, a cellular
  automaton run seeded by the member's code, not an identicon, dither,
  glyphs or strokes: it is squares only, which is all the desktop's
  quads and the terminal's half blocks draw, it holds from 104 px to 4
  by 2 cells, and it reads as computation. It uses the five chat grays
  and never the accent; the human's tile is inverted and symmetric. The
  rule, the alternatives and their reasons are in
  [generative-avatars.md](generative-avatars.md).

These were open questions, settled here. Change them here first.

- The SWARM tab (`ChatTab::Swarm`) is a channel's only: an open
  channel's bar reads CHAT, TERMINAL, SWARM, so the earlier tabs keep
  their places. A project never shows it, and a channel member's own
  chat keeps CHAT and TERMINAL; leaving the channel puts CHAT back.
- SWARM is a list tree, not a canvas (RUS449, for COO2's "live tree of
  the new structure"): folding, status dots, the spinner, guides and
  native desktop rows all exist for lists, so it reads like MEMBERS in
  both front ends. The four-level canvas (archived, active, runner,
  main), its gliding slots and its own view over the chat were removed;
  the GRAPH canvas (`Viewport`, `CanvasPen`) stays.
- A member's merge shows on its own row (the entry under test, else
  waiting, else the newest finished; a superseded one never), in place
  of the RUNNER and MAIN levels; the channel's row sums up the queue,
  and QUEUE remains the queue's own place.
- The factory stage comes from the hub on the channels list
  (`AgentSummary::factory`, `event_loop/channels/member_stages.rs`), as
  the UI can't tell building from shipping; a member in plan mode with
  none reads `planning`. Progress prefers the member's live todos, as
  its card does, then the plan the hub follows for a cloud member.
- Active agents start open. A member whose task is done with nothing
  under it still working, failed or held folds under its parent's
  `N finished` row, and archived members under ARCHIVED; both start
  closed. System members (the merge runner, the supervisor) stay in
  MEMBERS and QUEUE, not the tree.
- SWARM rows have no hover card: the second row says what the card
  would. The tree is rebuilt only while SWARM is drawn, and a redraw is
  asked for only while a merge under test is on screen.
- SWARM shows its list or its graph (RUS471, for COO2's "list and graph
  modes"), switched by a `List | Graph` strip at the top of the tab's
  body, drawn with the shared tabs component as REPO's filters are. Not
  in the panel's header bar: the desktop draws that bar itself, and a
  body strip looks the same in both front ends. List is the tree above,
  unchanged.
- Graph draws each machine as a rounded box: this computer (always
  first, even with no one on it) and each cloud machine (its name from
  the fleet, else `cloud · CODE` until the fleet names it). The box's
  title is its placement mark, name and state; each slot inside is two
  rows, the agent's icon, code, agent and state word (working, starting,
  held, failed, idle, empty), then the list's second row. Waiting reads
  as starting, done as idle with its task's `✓`.
- Under the machines Graph draws how their work reaches the target
  branch, as boxes of the same shape in bands, top down
  (`app/swarm/graph/pipeline.rs`, built from the channel's
  `MergeQueueView`):

  ```text
  ╭─ ☁ aura-r1 · ready ────╮   ╭─ ☁ aura-r2 · ready ────╮
  ╰────────────┬───────────╯   ╰────────────┬───────────╯
               ▼                            ▼
  ╭─ ⎇ aura/footer-rus3 ───╮   ╭─ ⎇ aura/header-rus4 ───╮
  │ ⠧  q17 a1b2c3d testing │   │ ●  q18 9f8e7d6  queued │
  │    RUS3 · build 42% ·… │   │    RUS4 · leaf 2 pass… │
  ╰────────────┬───────────╯   ╰────────────┬───────────╯
               ▼                            ▼
  ╭─ leaf 1 · checking ────╮   ╭─ leaf 2 · passed ──────╮
  ╰────────────┬───────────╯   ╰────────────┬───────────╯
               └──────────────┬─────────────┘
                              ▼
                ╭─ ☁ aura-queue-8ca… · running ─╮
                │ ⠧  MRU1 merge-runner  working │
                │    root of 2 leaves           │
                ╰───────────────┬───────────────╯
                                ▼
                ╭─ ⎇ main ──────────────────────╮
                │ ●  cypher-asi/aura-harn… open │
                │    2 on the way               │
                │ ●  q16 RUS2            3m ago │
                │    abe1adc0 · aura/links-rus2 │
                ╰───────────────────────────────╯
  ```

  - **Branches.** One box per branch with the branch mark: every waiting
    or running entry of an agent in the tree; with none, the agent's
    newest entry while that is a failure still to fix; with neither, the
    branch the agent has checked out (`AgentSummary::workspace`) when it
    is not the target and the queue shows no entry of it, as `not
    shipped`. An entry's slot is its id and commit with `testing`,
    `queued`, `parked` or `failed`, then its agent, how far it is
    (`build 42%`, `#2 in line`, why it failed) and where the tree has it
    (`leaf 2 checking`, `at the root`).
  - **Leaves**, only when the queue runs a tree of checks
    (`MergeQueueView::leaves` above 1, or an entry that says a leaf
    holds it): `leaf N` with `idle`, `waiting`, `checking`, `narrowing`
    or `passed`, and a slot per entry it holds, of this channel or
    another on the repo, four listed and then `+N more`. A leaf has no
    placement mark: it is a check worker on the runner's machine, and
    is drawn as a machine only once it runs on one.
  - **The runner**: its cloud machine, or `merge queue · this computer`
    when the hub tests merges itself. Its first slot is the merge
    runner (`testing 4 together · build 42% · 3 queued`, and `root of N
    leaves` with a tree), then every entry under test there: the whole
    batch without a tree, the entries at the root or running alone with
    one.
  - **The target**: the branch with the repo (`owner/name`) and `open`,
    `held` in `warning` or `broken` in the failure color with the
    reason, then its three newest landings (the entry and its agent,
    how long ago, the commit and the branch).

  An agent's machine is wired to its branch, a branch to where its entry
  is (its leaf, else the runner), every leaf to the runner and the
  runner to the target. A branch that is not shipped, or whose entry
  failed, has no wire down. Where the queue is in its tree comes from
  the queue itself (`MergeEntry::place`, sent as
  `MergeEntryView::place`), never from the sentence in an entry's
  detail. With no queue known yet, a cloud runner keeps a box of its
  own and one on this computer a slot in its box, as before.
- A slot is an agent on a machine: a placed member, and the subagents it
  spawned there, nested under it. The data has no machine capacity, so
  `empty` shows only on a machine with no one on it (this computer at
  rest, a stopped runner). Archived members are left out, their
  machines gone, and so is the supervisor, which watches the app.
- Who runs whom is drawn as wires from a machine to the machines of the
  agents its agents run, layered top down by a breadth-first walk, with
  the pipeline's bands under the last layer. A wire runs along a lane in
  the gap under its layer (`app/swarm/graph/route.rs`): boxes that go to
  the same boxes share a lane (every leaf into the root), and lanes that
  keep a column clear of each other share a row, so a gap is as tall as
  its wires need. An edge that skips layers (a member's branch when its
  machine is above other machines, a branch whose entry is at the root
  past the leaves) goes out to a gutter right of every box, down it and
  back in above its box; each such box has a gutter column of its own. A
  relationship no wire shows (same layer or backwards) is `← CODE` on
  the slot. Placement
  comes from the app: `PlacementState` carries the machine's name
  (`machine`) and the placed agent whose machine a spawned agent runs
  on (`runs_on`), so nothing is guessed in the UI.
- Graph is drawn on the cell grid in box characters, not on a hosted
  canvas, so the terminal and the desktop match and GRAPH's canvas is
  untouched. Boxes share the panel's width between 24 and 40 columns;
  what overflows pans at zoom 1 by the wheel (sideways with Shift or a
  tilting wheel) or a drag, and the strip then says `drag or scroll to
  pan`. A click on an agent's slot opens its chat; on the runner's, or
  an idle leaf's, the runner's panel; on an entry's, wherever it is
  drawn, that entry's details as QUEUE opens them; on the target's
  first slot, the repo's page. While the queue has an entry under test
  the graph is drawn again every 2 s, as the list is.
- The choice is the user's: kept in `ui_selection.json` with CHANNELS'
  order and groups (`LastSelection::swarm_view`, List in older files)
  and shared by every desktop tab.

- Header text is the secondary gray (`list_secondary`), in capitals, on
  the content face at item size. A heading's count is secondary terminal text (`design::header_fact`).
- Headings, items and the search row share one leading
  column: the desktop centres a one-column mark (an agent's dot, the
  spinner, `#`, `@`) across the two-cell icon column, where it draws the
  chevron and the other icons, rather than in the column's first cell.
  `StatusIcon::hosted` tags such a glyph when the front end draws
  icons, and the frame hands it on as a centred-icon run
  (`RunKind::CentredIcon`); a terminal is unchanged.
- A heading and the pinned row are a single-line row tall on the
  desktop in every list, two-line and four-line lists included
  (`ListBand::single`, `heads`, `pinned`). A list scales its items'
  lines, its headings and its pinned row by one factor so they fill its
  panel exactly; the pinned row reaches the bottom border's stroke, or
  the panel's foot with the borders off. Headings keep their capitals:
  their label is already the items' size.
- A side panel's info document (POLICIES, HOST, an empty QUEUE's note)
  and a channel's INFO are single-line list rows on the desktop: each
  section header and line is as tall as a CHANNELS row, never the grid's
  own row height. Wrapped prose gets a row a line, so one panel never
  mixes two pitches. Only REPO's filter strip, chips rather than headers
  or items, stays a grid row tall.
- Plain and foldable headings start their label at `NAME_COLUMN`. Plain
  headings leave the icon column blank.
- A label with nothing after it may run to the border, as a name does.
  One followed by a count or button keeps a blank before them and the
  inset after.
- The two button sizes differ only in padding, 1 and 2 columns. Both are
  one row tall.
- A button's icon and its label are `ICON_COLUMNS` and `ICON_GAP` apart,
  as a row's icon and name are: `⧉  Copy`, never `⧉ Copy`, so the
  desktop's two-cell icon leaves a blank before the label.
- A copy button keeps its width in both states. The copied state lasts
  2 s and is drawn in the accent.
- An attachment token in the chat input is one object, drawn in the
  accent (`attachment_token`, the same role as `button_done`) rather than
  a color of its own, so a theme change carries it. It edits as one
  character (one Backspace or Delete takes it and its preview, the
  cursor steps over it, a selection takes it whole), and a click on an
  image's token opens the image as a click on its thumbnail does: the
  desktop shows the hand over it.
- The copied mark is Carbon's `checkmark` (`Icon::Checkmark`, U+10F023),
  drawn wherever the front end draws icons; a terminal shows its
  fallback, `✓`, so its text and widths are unchanged.
- INFO's copy buttons (CHANNEL copies the `#slug`, PROJECT the folder
  when there is one) are always shown, not only on hover, so the button
  does not flicker as the pointer moves onto it.
- The LOG tab's button reads `Copy` like every other copy button (it
  read `Copy log`). It shows `✓ Copied` when clicked, not when the
  clipboard reports back.
- No blank row follows a section's content: removed between channel
  INFO's sections, above CHANNELS' group headings, and around every day
  heading. A day heading is one row (`HEADING_ROWS`) however tall the
  items under it are; QUEUE (four rows an item) and HISTORY (two) walk
  their rows by height with `app/days.rs`' `line_of`, `row_at_line` and
  `rows_that_fit`. `HeadingGap` stays for whoever needs it; nothing in
  the side panel does.
- A row that folds what hangs under it (a member with subagents, a TASKS
  plan or round, REPO's uncommitted changes, a FILES folder) draws the
  heading's chevron, `fold_chevron` (`list_heading.rs`), in its own icon
  column: `Icon::FoldOpen`/`FoldClosed` in `icon_color`, hosted where the
  front end draws icons. A thread's message headers in INBOX draw it as
  an `IconView` Small, with the message's text under the names.
- Documents (POLICIES, HOST, a process's detail, QUEUE's lines above its
  list and an entry's detail) head their sections with
  `Info::list_headings`, not `ListHeading` rows: the title in capitals in
  `heading_text`, from the column the document's facts and items start
  in (its indent), a muted note after it, and no blank row above it. A
  document sits inside the panel's side padding and its notes are words,
  not counts, so it keeps its own columns while taking the heading's look.
  The flag travels in `InfoDoc` so the desktop lays it out the same.
- `Info::buttons` draws `Button`s (Small, hover from the flag). HOST's
  actions use it, right under the last section, each label in the facts'
  column. QUEUE's actions (Hold, Resume, Clear the history, an entry's
  Queue again, Run next, Cancel) and `← QUEUE` are Small buttons on lines
  of their own (`renderer/channel_queue/buttons.rs`), and only the
  button's columns take the pointer. MEMORY's `← MEMORY` is one too.
- A QUEUE entry's row (RUS387) never shows its actions: the pointer only
  lights the entry, so nothing covers the top right. Its actions (Queue
  again, Let it run, Run next, Cancel, each where its state allows), then
  Open agent and Open PR page where they apply, are the entry's
  right-click menu, the app's one context menu (`MenuTarget::Merge`,
  `app/apps/channels/queue_menu.rs`), so it looks and works as every
  other row's. The menu keeps the merge's id, and the entry stays lit
  under it, as a member's row does. The detail keeps its buttons.
- The top right of a QUEUE entry is the code of the agent that pushed
  it (`RUS376`), not its name (`rust-engineer #376`), against the row's
  inset as RUS381 lined up the other code columns. It is the chat's
  agent link (`agent_link_style`, a hand over it): a click opens the
  agent in the main panel the way a code in the chat does
  (`open_agent_link`). The detail's `Agent` fact names it by the same
  code. A label the app can't resolve to an agent (another user's, or a
  code it doesn't know) stays plain, as the queue gave it; no code is
  guessed from a role and number, since registry prefixes are not
  always the role's abbreviation. A narrow row drops the code.
- In a terminal the same holds: a right click opens the same menu and
  its keys work once it is open. No key opens it, since the panels take
  no keys and letters go to the input; without a mouse an entry's detail
  still has its actions as buttons.
- A QUEUE entry's branch opens its details in a modal (RUS387,
  `Dialog::MergeEntry`, `renderer/modals/merge_entry.rs`), the app's
  standard dialog (RUS423): the model picker's `Modal` at
  `STANDARD_WIDTH`, centred, with a close button; Esc, the button and a
  press off it close it, as every dialog, in the terminal and on the
  desktop's grid. Long values wrap. It is the first
  modal with links in it: it records their places when drawn and
  `modal_mouse` lights and follows them, and a drag over its body
  selects its text. A testing entry's `Live run` opens the entry panel
  over the chat on it (`open_merge_entry`, the live run view) instead of
  drawing the live run again.
- QUEUE's order (RUS387): newest queued first, the higher id on a
  tie, in the hub's view and again in the app (`newest_queued_first`),
  days by queue day, so the list never reshuffles. IN FLIGHT, `waits
  behind` and `starts in` read one run order (`aura_exec_merge_queue::
  run_order`). The coordinator's `queue_status` stays by last change.
  QUEUE's row dots are hosted (`StatusIcon::hosted`), centred under the
  day headings' chevrons on the desktop.
- `Icon::Launch` (Carbon's `arrow--up-right`, a bare arrow with no box
  around it, `↗` in a terminal) is the
  external-link arrow: a square Small button that opens a page outside
  the app, as QUEUE's arrow opens an entry's PR or branch on GitHub.
- KERNEL's kind, what and group columns (`renderer/record_panel.rs`,
  `fit_column`) stay in capitals: they are data columns, not headings.
  Only their status dot's gray moves to `icon_color`.
- REPO's filter strip is the tabs component (`draw_tabs` over a
  `TabLayout` whose cells are the filters shown, each its label with a
  blank on each side). Its overflow marks stay `‹` and `›` in
  `icon_color`: no left chevron is among the icons, and adding one means
  regenerating icon data.
- TASKS' marks (`☐`, `⊘`, `✓`) and the PROCESSES status glyphs stay
  glyphs, the gray ones in `icon_color`.
- The footer's placement switch (`host_tab::split_footer`) is chrome with
  its own sweep, but it lights as a text button: its label and a column
  either side (`padded_button`) carry the mark of a small `Button` with
  that label (`Button::marked`). The context ring past it lights and
  takes clicks over the same padded columns, and the desktop, which
  draws the ring itself, lights it in `text_button_box` with
  `fill_button` (`context.rs`), so both match the icon buttons.
- Code-block and boot-log copy buttons are `components::CODE_COPY`, a
  labelled small `CopyButton` (`  ⧉  Copy  `, eleven columns, the room
  `✓  Copied` takes). The chat's cached lines hold it at rest; its hover
  and copied states are painted over its cells each frame
  (`renderer/chat_panel/copies.rs`), keyed in the copy-button registry
  by the chat line it sits on (`CopyKey::ChatCode`), so a click shows
  `✓ Copied` at once without laying the block out again. The chat keeps
  its own hit list for the click (`CodeCopyHit`), as the code a button
  copies is not cloned every frame. `drop_covered_code_copies` compares
  the drawn text with the state it painted.
- The desktop native chat's code copy button stays an icon. A click
  covers it with the code box's shade and Carbon's check mark in the
  accent until `COPIED_FLASH` passes (`HostedChat::copied`,
  `CopyKey::NativeCode`). The button and the language share a row above
  the code, and the box ends an empty row of the same height below it,
  so a code block is padded as much below its code as above.
- A copy button the grid draws in a block's rows (a boot console's on
  its header) is handed to the native chat with the block
  (`ChatBlock::copies`, from the chat's `CodeCopyHit`s). It is its own
  spot, matched before the row's fold toggle, so a click copies
  (`ChatAction::CopyRow`, `CopyKey::NativeRow`) and never folds the row;
  the rest of the row still folds it. Until `COPIED_FLASH` passes the
  desktop paints the grid's copied button over its cells
  (`HostedChat::copied_row`).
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
  two builders are all the drawers add to `ListHeading`; the side
  panel's one addition is the shared `fold_chevron` above.
- A drawer row under the pointer (an item, a merge, a queued message,
  the header, "Finished to-dos", `Show less`) changes only its fill to
  `surface_hover`: every cell keeps its symbol and its content-face run,
  so no text moves (`renderer/tests/todo_drawer_hover.rs`,
  `renderer/queue_panel/tests/hover.rs`, and the desktop's
  `shell/pointer/tests/todo_hover_steady.rs` and `queue_hover_steady.rs`,
  which compare every glyph's place at display scales 1 to 2). A queued
  message is cut to the columns beside its actions whether or not they
  show, so they appear in blank columns and the headline stays put. A
  row goes back to rest when the pointer leaves it for the desktop's
  chat or the window (`App::clear_hover`).
- The to-do drawer scrolls with the wheel and `Alt+PgUp`/`PgDn`
  whenever it leaves entries out, as QUEUE does, in the rows it already
  takes; it has no scrollbar.
- A queued message's actions are small `Button`s; Send Now reads
  `→ Send Now`, icon first, as every icon-and-label button does. Its
  words are `item_text` (`list_primary`, content face), as the headline
  beside them is, `on_selection` on a selected row; its icon and padding
  keep the button's colours and mark, so it lights and takes the click
  as one button (`renderer/queue_panel/actions.rs`). The desktop takes a
  text button's content-face cells as its own (`paint/brush/buttons.rs`).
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
  (the attach button and Stop are three columns each). A front end that
  draws icons still draws the `+` across its cell and the next.
- Every icon button in the desktop is one square, the window title
  bar's: `icon_button_side`, 23 px at the default font, with a 16 px
  icon in the middle, whatever the button's columns or size in the grid
  (dock, queue, drawers, input, rows, headings). Grid footprints in
  columns do not change, so terminal layouts and hit areas stay as
  they were, except in headings, which leave `BUTTON_GAP` between their
  buttons (below). The panel bars' expand (maximize/restore) box was already
  the square; it, the close and `*` boxes and the icon tabs lose their
  border and light with the title bar's hover fill, a shown icon tab
  and an on `*` box in the accent. The labelled tabs and the title box
  keep their outlines.
- Buttons side by side in a heading leave `BUTTON_GAP` (one column)
  between them, the gap `Info::buttons` already left: a drawer's
  `+N more`, maximize and fold toggle, and the copy button after a
  heading's actions. Each small icon button's 28 px square is wider than
  its three columns, so without it neighbouring squares overlapped. A
  terminal reads `+4 more   ⤢   —`; the hit areas move with the buttons.
- A button with words lights on the desktop as the icon buttons beside
  it do: the `icon_button_side` height, centred on the row, corners
  rounded to `ICON_BUTTON_RADIUS`, reaching past its cells as far as a
  small icon button's square does, so every fill in a mixed row has the
  same gap. Every text button on the grid takes it (drawer `+N more` and
  `less`, QUEUE and HOST actions, labelled copy buttons, `→ Send Now`).
- The footer's approval level (`YOLO`, `ASK`, `STRICT`) is a text button
  lit as the placement switch and the context ring: its label and a
  column either side. A click opens its dropdown, which lists the three
  approval levels only. The permission mode (agent, plan, read-only,
  debug) is a footer part of its own and is not in it.
- The footer's model name (`Opus 5.5`, or `GATE`) is a text button too:
  its label and a column either side, marked as a small `Button`, lit
  with `button_hover` under the pointer and showing the hand cursor on
  the desktop (`App::hovers_model_button`). A click opens the model
  picker (`Dialog::ModelSelector`, as `/model` does) for the chat on
  screen, the channel's or a member's; a pick sets the model as the
  picker always has, and the name follows once it is recorded
  (`app/model_button.rs`, `renderer/hud/buttons.rs`). The thinking
  level, the account slug, the alerts and the stats stay text: no
  hover, no cursor change, no click.
- The approval dropdown's rows read as the button does, `YOLO`, `ASK`
  and `STRICT`, with `current` beside the level in force, as the
  placement menu marks where an agent runs. The levels' descriptions
  stay in `/approval`, so the menu stays narrow. The button's label
  changes once the switch is recorded (`UiCommand::SetApproval`), as
  after `/approval` and Shift+Tab.
- Stop is an icon alone, `■`, a small icon button of three columns like
  the attach `+`, in the failure red.
- The chat panel's view header titles (`renderer/detail/`: a process's
  kind, a status in capitals) are a bar's title and status in the
  status's color, not list headings, so they keep their colors.
  `renderer/plan_doc/` draws no hand-made headings or chevrons.
- Images open in the image viewer, a modal over the whole screen, not
  in a view over the chat panel: an image wants all the room there is,
  and the modal already has the rules for closing (Esc, a press
  outside) that every dialog shares. It replaced `DetailView::Image`.
- The viewer's box fills the modal's room (`Modal::width(u16::MAX)`,
  a body `body_room` lines tall) and the image is centered in it, fitted
  with its aspect ratio kept.
- On the desktop the viewer is a lightbox over the app dimmed, not a
  modal over an emptied screen: the image stays in the context it was
  clicked in. It has no close button or arrows on screen; Esc, a press
  off the image and the keys do it. It fades rather than zooms from the
  thumbnail, as the picture is drawn texel for pixel.
- A thumbnail has no box of its own: a gray box larger than the image
  letterboxed it in bands. Its border hugs the image instead, and its
  box is the image's shape.
- The viewer never enlarges an image past its own pixels on the
  desktop: a small image is shown 1:1, centered, and a large one is
  shrunk with Lanczos3 to the body's physical pixels. It reads the
  original in the app's upload store first, then the bytes in memory;
  the thumbnail beside the original (`docs/attachments.md`) is for the
  chat's inline image only. A terminal's cells are coarser than any
  image, so there the image fills the body.
- The arrows stop at the ends rather than wrap: wrapping would jump
  from the newest image to the oldest without a cue. The arrow of an
  end stays, in `faint`, and does nothing.
- The arrows are the `‹` `›` glyphs as lone-mark small buttons on the
  bottom border, around the type and size: the icon set has no left
  chevron (as for the vault's back mark), and a mark lights as an icon
  square on the desktop. One image shows no arrows.
- The gallery is the images of the conversation on screen in message
  then attachment order, then the images waiting in the input in chip
  order. It is taken when the viewer opens; an image that arrives
  while it is open joins the next time. A failed upload is left out.
- The terminal shows the viewer with the same keys and clicks, its image
  as half-blocks or octants, and over them in Kitty terminals as
  pixels: the viewer's is the only placement while it is on top.
- Switching between CHAT and TERMINAL moves the input box, not the
  panel's title bar: the border that changes is the rule on the box's
  top, which on TERMINAL becomes the column's bottom corners. It slides
  with the box rather than fading in place; the tab accent above it
  already swipes (the kit `Tabs` accent, `TabsAccent`). The new tab's content shows at once;
  only the box and the stack above it move, with no cross-fade between
  the two tabs' bodies.
- Only a switch slides the box: the same window tab, agent or channel
  and column, the chat tab flipping between CHAT and TERMINAL (a click
  on the tab, `$`, Esc). Another agent, a resize or a view opened over
  the chat shows the new layout at once. A switch while the box moves
  starts a full `FOLD` from where it is drawn, so nothing jumps; a
  slide past its `FOLD` is dropped before the frame is painted, so none
  is left part way. A terminal switches at once and keeps its layout.
- A run's output (a merge over the chat, the merge runner's panel)
  wraps at words and paths, never mid-word when a break point is on
  the row: after whitespace, after `/` or `\`, and after `::`. A word
  too wide for a row of its own breaks where it overflows. Each row
  after a line's first starts under the line's text (a hanging indent:
  the document's two columns plus the line's own leading spaces, at
  most half the width), so a wrapped line reads as one
  (`renderer/detail/wrap.rs`, `hang_wrap`). Records, processes,
  threads and code keep their own wrapping.
- Wrapping always follows the panel's width; the expand (maximize)
  button doesn't turn it off. Expanding or restoring wraps the run
  again at the new width once (each line measured once), and the view
  stays on the line it showed: it scrolls by lines, not rows.
- The footer's `N-M/total` counts lines, not screen rows, in both
  panels: a line wrapped over three rows counts once, so the total is
  the same at every width.
- A merge over the chat opens at its top, its facts first. Scrolled to
  its bottom it follows the run's output as it comes; scrolled up it
  stays put and, while the merge runs, its footer adds `· N more below,
  End follows`, as the merge runner's panel does.

- Chat message rows (the **Message row** component): one group a run
  of messages from one author with no quiet longer than 10 minutes
  (`GROUP_WINDOW_MS`) between them; Slack's window is about 5 minutes,
  but an agent's turn runs longer through its tool calls. The harness's
  notices belong to nobody: they never head or break a group. The user
  is named by the signed-in zOS user's name, `You` with nobody signed
  in. The chat's agent is the coordinator's code in its channel, else
  the agent's code, else its name. The name is `text` (the chat's
  first tier; the theme's `primary` is for text on a fill) and the time
  `secondary`, neither bold. The time is a clock time, `12:58 PM`,
  dated on another day (`Nov 26, 12:58 PM`) and with its year before
  this year, the same in both UIs (`components::clock_time`). The
  user's messages take the same row: their frame and `→ ` prompt are
  gone, their words stay `foreground`. The gutter is taken off the
  column's left before the rows are laid out, so steps and diffs keep
  their columns; a column under 30 columns of text keeps none, and its
  headers go without avatars.

- Notices lead with a text label, not an icon: the icons have no merge,
  git or sign-in glyph, and one would need new icon data for one use.
  The label's `secondary` over the words' `muted` sets it apart; a
  notice of no known kind needs no lead, its gray tier is enough.
- A notice's duplicate is fixed where it is posted, not only drawn:
  `notices::handle_notice` posts a notice's line only when its prompt
  goes into the running turn, the one case the chat never shows the
  prompt. The draw-time guard is for chats saved before.
- A notice says counts in words: `2 commits`, `1 commit`, `3 member
  branches`, never `commit(s)`.
- Inbox messages in the chat (the **Inbox row** component): the fold
  chevron, not an envelope (`✉`), leads the row, because the row opens
  and the chevron is the design system's sign for that; the envelope
  read as a stray glyph in gray monospace. The sender's code is set
  apart as an identifier, as agent codes are in prose, and the subject
  takes the chat's first tier, not `muted`, since it is what the agent
  said. The headline wraps instead of being cut, so the whole subject
  is always readable closed. The verbs are `replied`, `assigned` and
  `wrote`, one per `InboxKind`. On the desktop the row is prose
  (`Element::Inbox`) rather than grid cells. The one-line `✉ …` notice
  aura-app shows when a message goes into a running turn is a harness
  notice, not this row, and stays as it is.
