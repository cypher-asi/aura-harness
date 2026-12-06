# zui design

zui is a component framework for UIs drawn by a GPU or in a terminal. It
gives components whose logic is apart from their look, a style system of
its own (tokens, classes, variants, states and themes), one motion model
every component moves by, shared behaviors components attach instead of
writing again, a small layout engine and a display list any renderer can
draw. The AURA desktop app (`repos/aura-harness/crates/surface/aura-desktop`)
and the terminal UI it shares its state with are its first users; nothing
in zui knows about them.

## 1. Where the app's UI is today

- `aura_ui_terminal::App` (about 186k lines) holds the UI's state and draws
  every panel into a ratatui cell grid with the widgets of
  `aura-ui-widgets` (Button, ListHeading, list_row, CopyButton, Dropdown,
  Modal, PlanCard, menus).
- `aura-desktop` (about 65k lines) turns those cells into quads
  (`paint/`, `scene.rs`) and draws some pieces itself in pixels: the title
  bar (`tab_bar/`), the panel bars and tabs (`chrome/`), the native chat
  (`chat/`), popups (`shapes/popup`), the overview (`shell/overview/`), the
  lightbox (`viewer/`) and the canvas (`canvas/`).
- Tokens are spread over `aura_ui::design` (sizes, `FOLD`,
  `fold_progress`, `FoldMotion`, `icon_button_side`), the colour roles of
  `aura_ui_widgets::design` and the palettes of `aura_ui_widgets::themes`.
- Every animation (fold, input slide, strip slide, overview zoom,
  lightbox fade, tab swipe) is a small state type of its own over
  `FoldMotion`. Pixel components learn about cell components through cell
  "marks" (`Button::mark`, `text_button_mark`).
- Nothing separates a component's logic from how it looks.

## 2. Where zui lives

zui is **a project of its own at `repos/zui/`**: its own Cargo workspace,
`Cargo.lock`, `clippy.toml` (the harness's lint set), `CHANGELOG.md` and
`changelog.d/`, as `repos/aura-db` is. Harness crates depend on it by
path (`../../../../zui/crates/zui`); zui never depends on them.

A crate in the harness workspace would inherit `workspace-hack` and the
harness's workspace fields, so another project could not take it alone.
zui uses only the standard library; `crates/zui/tests/it/independence.rs`
fails if a manifest names an aura crate or any dependency outside the
project.

| Crate | What it holds |
|---|---|
| `zui` (`crates/zui`) | The core: `geom`, `style`, `motion`, `behavior`, `component`, `layout`, `paint`, `event` |
| `zui-kit` (`crates/zui-kit`) | The standard components, one folder each, and the default theme: `button`, `icon_button`, `copy_button`, `collapsible`, `divider`, `list_row`, `list_heading`, `list`, `menu`, `panel`, `tabs`, `popup`, `tooltip`, `text_input`, `modal`, `form_panel` |

The merge queue (`.aura/queue-check.sh`) checks a change under
`repos/zui/` with `cargo fmt --check` and zui's own build or test, and,
once the harness's `Cargo.lock` lists `zui`, the harness crates that
depend on it. zui's changelog fragments are filed under
`Project::ZUI` (`aura changelog --project zui`).

## 3. The component model

```mermaid
flowchart LR
  E[Event + Cx now, bounds] --> U[update: props, state] --> M[Message]
  U --> S[(State)]
  S --> V[view: props, state] --> N[Node tree: classes, variants, states]
  N --> R[resolve against Theme] --> L[layout with TextMeasure] --> P[paint] --> D[DisplayList]
  D --> G[GPU quads] & C[terminal cells]
```

A component is a type implementing `zui::Component`:

```rust
pub trait Component {
    type Props;
    type State: Default;
    type Message;
    fn update(props: &Self::Props, state: &mut Self::State, event: &Event, cx: &Cx)
        -> Option<Self::Message>;
    fn view(props: &Self::Props, state: &Self::State, cx: &ViewCx) -> Node;
}
```

Its three parts are kept apart, each in a file of the component's folder
(`components/<name>/`):

- **Logic** (`mod.rs`): props, state, messages and `update`. It is pure
  and is told the time (`Cx::now`), its last laid-out bounds
  (`Cx::bounds`), the theme (for motion timings, `Cx::motion`,
  `Cx::duration`) and the last frame (`Cx::frame`, where `Cx::child(key)`
  finds a child's bounds), so it is tested with no renderer and no
  clock.
- **Presentation** (`view.rs`): `view` returns a `Node` tree of boxes,
  text, icons and images. A node carries a key, style classes, variants,
  its interaction states and layout intent (row, column or stack; hug or
  fill). It cannot carry a colour, size or duration: the types have no
  field for one. The only numbers it holds are dynamic ones, such as a
  progress fraction, and the animated values behaviors produce (opacity,
  offset, scale, reveal).
- **Look** (`style.rs`): the component's default rules, a `StyleSheet`.
  The kit's default theme is the union of every component's rules; an
  app's theme overrides any of them.
- **Tests** (`tests.rs`): its logic, driven by events, with no renderer.

Components combine two ways:

- **Composition.** A parent's view embeds its children's views; its
  update forwards events to them, each with its own bounds from the last
  frame's layout (`cx.child(&key)`, which reads `Frame::bounds`).
- **Extension** (the "inheritance"). `Specialize` makes a component out
  of a base one without copying it: it maps its props to the base's, adds
  state of its own (`Extra`), turns the base's messages into its own and
  may decorate the base's node (add classes or variants, wrap it).
  `Specialized<S>` is then a `Component` like any other, and can itself be
  specialised. `IconButton` is `Button` with the `icon` variant;
  `CopyButton` is `Button` with a `Flash`; `Tooltip` is `Popup` with the
  `tooltip` class.

Rendering a tree takes three steps, `zui::render`: resolve each node's
style against the theme, lay the tree out, and paint it into a
`DisplayList`. The `Frame` it returns holds the list and the laid-out
rectangle of every keyed node, for hit-testing and the next update.

## 4. The style language

CSS-like, written as typed Rust; there is no text parser.

- **Tokens** are named values, as CSS custom properties are: colours,
  lengths (spacing, radii, sizes), type styles, shadows, durations and
  easings. Well-known names are constants in `zui::style::token`
  (`COLOR_ACCENT` is `color.accent`, `RADIUS_BUTTON`, `DURATION_FOLD`,
  `EASING_STANDARD`...). An app adds its own the same way
  (`Token::new("aura.color.plan")`).
- **Values.** A declaration's value is `Value::Token(token)` or a
  literal. A token the theme lacks, or of the wrong kind, resolves to the
  property's fallback, and `Theme::check` lists every such reference, so
  a test can require that a sheet references only tokens that exist.
- **Selectors.** `Selector::class("button").variant("large").on(State::Hover)`.
  The states are `Hover`, `Pressed`, `Focused`, `Disabled`, `Selected`,
  `Open` and `Done`. A rule matches a node with the class, every variant
  and every state it names.
- **Cascade.** Specificity is (states named, variants named), compared in
  that order: class < class+variant < class+state < all three. Rules of
  equal specificity apply in sheet order, so a later rule wins a tie. A
  rule sets any subset of: fill, text colour, border, radius, padding,
  gap, width, height, type style, opacity, shadow and transition.
- **Themes.** A `Theme` is a token map and a sheet. `Theme::extend`
  overrides tokens or appends rules, so day, night and the palettes are
  token swaps over one sheet, and an app's look is rules over the kit's.

## 5. Behaviors and the one way to animate

Components attach behaviors as fields of their state and call them from
`update` and `view`; none reimplements one.

**Motion** (`zui::motion`), the one way anything moves:

- `Easing`: `Linear`, `CubicOut`, `CubicIn`, `CubicInOut`, each with its
  inverse.
- `Lerp`: how a value goes between two (`f32`, `Point`, `Size`, `Rect`,
  `Color`).
- `Transition<T: Lerp>`: from, to, a start instant, a duration and an
  easing. `value(now)`, `progress(now)`, `running(now)` and
  `retarget(to, now)`. Turned back to where it came from, a transition
  runs the same curve backwards from where it got to, through the
  easing's inverse, so it neither jumps nor restarts: with the standard
  curve that is exactly `FoldMotion::reversed` (RUS481's collapsible fix,
  RUS469's overview zoom). Sent to a new target, it starts from its
  current value.
- `MotionSpec`: a duration and an easing read from tokens
  (`MotionSpec::from_theme(theme, DURATION_FOLD, EASING_STANDARD)`); the
  standard one is 150 ms, cubic ease-out, today's `FOLD`.
- `Presence`: enter and exit (`Hidden`, `Entering`, `Shown`, `Exiting`),
  reversible mid-flight; popups, the lightbox, the overview.
- `Expand`: collapse and expand; its `fraction` is the node's `reveal`,
  and the chevron's turn comes from the same value.
- `Flash`: hold, then fade (`strength(now)`): the copy check and the jump
  flash.

**Behaviors** (`zui::behavior`):

- `Interaction`: hover, press, focus, disabled and selected, fed pointer
  and key events against the component's bounds; it yields the style
  `StateSet` and `Activated` on a release inside or Enter/Space.
- `Drag`: a press, a threshold, deltas and an optional axis lock
  (dividers, canvas panning, the overview row).
- `Scroll`: offset, viewport and content, wheel steps, clamping,
  scroll-into-view, the scrollbar thumb, and optional smooth motion on a
  `Transition`.
- `anchor::place`: where a popup goes for an anchor rectangle, a
  preferred side and alignment and the viewport, flipped and shifted to
  stay on screen.
- `Focus`: focus order, next and previous, wrapping.

## 6. Layout and painting

Layout works in abstract units, so one engine serves pixels (desktop) and
cells (terminal). It is a small flex model: `Row`, `Column` and `Stack`;
`Hug` or `Fill(weight)` sizes, with width and height from style when a
rule sets them; padding and gap from style; main-axis `Justify` and
cross-axis `Align`; `reveal` scales a node's height and clips it. A node
its logic placed (`Node::place`) goes at that rectangle from its parent's
corner, out of the flow and taking no room in it, as CSS's absolute
position. Text is measured through `TextMeasure`, which the backend
provides; `MonoMeasure` measures a monospace grid and is what the tests
use.

`paint` walks the laid-out tree into a `DisplayList` of: rectangles (fill,
border, radius, shadow), text runs (style, alignment across the box
from the inherited `text_align` property, and colour), icons by name,
images by id, clip and layer (opacity, offset, scale) pushes and pops,
and hit regions (key and cursor). `DisplayList::hit(point)` finds the
topmost region. A backend draws the list: the desktop turns it into its
quads, the terminal into cells.

## 7. Migration plan

Each batch is its own branch from the latest main, shipped through the
merge queue and merged before the next starts. Unless a batch says
otherwise, the app looks and behaves the same: the desktop's pixel and
quad tests (`shell/snapshot/*`, `fold_motion.rs`, `fold_samples.rs`,
`input_slide.rs`, `strip_slide.rs`) pass unchanged.

| Batch | What moves onto zui | Members working there |
|---|---|---|
| 0 Plumbing | This doc, the project, the queue's zui check, `Project::ZUI` | none |
| 1 Core | `zui` and `zui-kit` with their tests | none |
| 2 Bridge | `aura_ui::design`'s motion and sizes as zui tokens and `Transition`; the aura theme from `ThemeColors`; the display list painted as desktop quads and as terminal cells | none |
| 3 Window chrome | Title bar tabs and boxes, the desktop overview, the lightbox | none |
| 4 Panel chrome | Panel bars, the tab strip's swipe as `Tabs`, icon boxes as `IconButton`, dividers on `Drag` | none |
| 5 Primitives | Button, IconView, CopyButton, StatusDot, RowBadge, Progress, RelativeTime, DropMark, SearchField, Status; the button marks go | low |
| 6 Side views | Canvas and graph, flow minimap, workflow editor, BENCH, HOST, PROCESSES, settings, account, profile, FILES, REPO, TRACE | low |
| 7 Lists | ListHeading, list_row, agent_row, detail_row, list drawer, list bands, scrollbar, todo drawer, queue panel | RUS475, RUS478 |
| 8 Menus and modals | Menu, Dropdown, context menu, Modal, slash menu, model picker, folder picker, channel form, power menu | low |
| 9 Popups and cards | `shapes/popup`, hover card, member card, context popup, channel active card, tooltips, channel info, swarm view, gallery | RUS471, RUS474, RUS480, RUS482, RUS483 |
| 10 Chat | Header and avatar, notice, inbox, plan card, attachments, code blocks, tool rows, thinking, folds, scroll, hover and selection, input with IME, slides | RUS472, RUS476, RUS477, RUS479, RUS481 |
| 11 Close-out | The superseded design and motion code and the cell marks removed; `docs/design-system.md` rewritten around zui; a test that lists UI modules painting without zui, with an empty allowlist | none |

Every batch has one shape: the area's logic and state become a zui
component (a kit one, or an app one in a `components/<name>/` folder of
the aura crate that owns it), its look becomes rules of the aura theme,
its motion moves onto zui's, and the old drawing code is deleted. Each
batch rebases onto main first and keeps the other members' changes;
batches 9 and 10 go last because most members are working there.

Status: batches 0 (q1166), 1 (q1177) and 2 (q1182) have landed. Batch 2
puts the bridge in place:

- `aura_ui::design::FOLD_MOTION` is the fold as a zui `MotionSpec`;
  `fold_progress` and `FoldMotion::reversed` run on zui's `Easing`
  (cubic ease-out and its inverse), so the app's folds and zui's
  `Transition` share one curve and one turn-round rule.
- `aura_ui::zui_look`: the design system's sizes (in cells) and motion as
  zui tokens, and the app's icons by the names zui nodes give them.
- `aura_ui_widgets::zui_look`: the zui theme of an aura `Theme`, and the
  cell painter (`cells::paint`) that draws a display list into a ratatui
  buffer, writing back each role's own terminal colour.
- `aura_desktop::zui_paint`: the window's zui theme in pixels (the icon
  button's square and corners, the label size, the palette), text
  measured with the window's fonts, and the painter that turns a display
  list into the window's quads (boxes, borders, text, icons, clips,
  layers).

Batch 3 (window chrome) moves the title bar, the lightbox and the
desktop overview onto zui:

- The title bar (`tab_bar`), the lightbox (`viewer/lightbox`) and the
  overview (`shell/overview`) are zui components of the app: their
  module root is the logic, `view.rs` returns the node tree and
  `style.rs` holds their tokens (from the palette and font) and rules,
  which `zui_paint::theme` lays over the kit's. Each paints through
  `zui_paint::draw`; `tab_bar/quads.rs` and the hand-written drawing of
  the overview and the lightbox are gone.
- The lightbox's opening and closing is a `Presence`, the overview's a
  `Presence` and its outline's glide a `Transition<f32>`, all on
  `FOLD_MOTION`.
- The desktop's painter writes into `scene::Layers` (text over,
  everything else under), resolves images through `zui_paint::Images`
  (the lightbox's picture, the overview's thumbnails) and draws the
  window's own glyphs by name (`zui_paint::glyphs`: minimize, maximize,
  the overview grid). The cell painter places text by its alignment.
- Pixel goldens (`aura-desktop/src/golden/`), recorded on the code
  before, pin the bar (idle, every box under the pointer, tabs at work,
  the overview open, crowded, a cut title, at 14 and 21 px), the
  lightbox (half open, open, loading, holding, failed) and the overview
  (at rest, the pointer on `+` and on a desktop, mid-glide, the zoom);
  they pass on the code after. Each later batch records its own first.
- `aura-desktop/tests/it/zui_only` fails when a UI file paints quads or
  cells outside zui and isn't on its allowlist, or is listed and no
  longer paints. The allowlist tags each file with the batch that
  moves it; the backend (the painters, the scene, the rasterizer, the
  GPU, the text system, the shape primitives and the image sources) is
  exempt by name, each with its reason.

Batch 3 landed (q1189). Batch 4, panel chrome, is split in two, as
large batches may be:

- **4a, the desktop's panel bars** (`aura-desktop/src/chrome`): titles,
  labelled tabs with the accent swiping over them in each tab style, the
  icon tabs, the close, `*`, expand and PLAN boxes, and an agent's header
  on its accent fill. `chrome/view.rs` and `chrome/style.rs` replace the
  bars' quads (`chrome/quads.rs` now only paints the views, and
  `chrome/tabs/draw.rs` is gone); goldens recorded first pass after. An
  agent's header bar is drawn in the theme of the palette on its accent
  (`zui_paint::themed` keeps a few themes), as it was drawn with that
  palette. The close box's cross is a window glyph (`aura.close`).
- **4b, left**: the terminal's panel chrome (`renderer/chrome`, `tabs`,
  `header`, `app_header`, `plan_bar`, `review_bar`, still on the
  allowlist as batch 4), the tab strip's swipe and slide as kit `Tabs`,
  and the dividers on `Drag`.

Batch 4a landed (q1190). Batch 5, primitives, is split too:

- **5a, the single-line field's columns**: RUS472's `line_view`
  (`floor_boundary`, `window`, `point_at` and their tests) moved into
  the text input as `zui_kit::text_input::line`, unchanged but for one
  thing: how many columns a character takes is the backend's to say
  (`CharWidth`), since zui takes no crate but the standard library.
  `aura_ui_widgets::components::line_view` is now a thin adapter that
  measures with `unicode-width` and keeps the spans in the aura theme,
  so every field (search rows, a heading renamed in place, the channel
  form) and its click-to-character tests are as before.
- **5b, the terminal's bordered widgets**: the header bar, status bar,
  progress bar and notice box draw through `zui_look::frame` (a box
  covering its cells, its outline in the theme's border style and the
  lines inside), and a fade over drawn cells is the cell painter's
  (`cells::fade`). A box with a radius has round corners in cells, a
  border 2 wide is heavy, and a box one row tall shows its top, as a
  terminal's box cut short does. A double border is drawn as a light
  one, zui's borders being one line.
- **5c, primitives and the cell brush**: the desktop's cell brush
  (`paint/brush`) paints its boxes (backgrounds, code chips, underline
  and strike lines, the cursor block, a lit text button's box) as
  display-list `Rect`s (`zui_paint::boxes`) and an icon button as a
  `Rect` and an `Icon` (`zui_paint::paint`), to the pixel as before.
  What a display list has no item for (text on a row's baseline, held
  shimmers, box-drawing shapes and popup corners, the animated spinner
  and aura glyphs) is the window's cell pen, `zui_paint::cells`, a
  backend file. `Button` is the kit's button as a node
  (`Button::node`: `button`, `icon-button` when square, `small` or
  `large`, `icon`, `Hover`, `Done`) and its colours are the kit's button
  rules over the aura theme's (`Button::style`); `CopyButton` and every
  button drawn as cells take them from there. Cell goldens of every
  primitive in every state (`golden/primitives`) were recorded first
  and pass unchanged.

Decisions of 5c:

- **The button marks go with the other cell marks, in batch 11.** A
  button's mark, like `ICON_MARK` and `SHIMMER_MARK`, carries a cell's
  meaning from the terminal's grid to the desktop's brush along every
  path cells take (the live frame, a fold's or glide's prior frame,
  popups lifted off it, a panel list's own buffer). Replacing marks by
  regions means per-row regions on each of those paths; doing it once
  for all three marks, as `ContentRun` already does for `CONTENT_MARK`,
  is batch 11's.
- **The cell brush writes display-list items on the cells it worked
  out**, as the line bridge writes runs on their rows, rather than
  laying out nodes: rows are painted on every frame that changes them
  and their geometry is the grid's. A cell's fill and ink are its data
  (each panel has a theme of its own), carried by the item as a run's
  backdrop is; no `Node::backdrop` is needed.
- **IconView, StatusDot, RowBadge, RelativeTime, DropMark and
  SearchField stay span builders.** They make words and colours, not
  boxes: their spans reach the cells through the line bridge (`Run`s)
  as each batch moves the rows holding them, as 4b's and 5b's did.

Batch 5c landed (q1213). Batch 6 moves the side views: the GRAPH and
TIME tabs (flow cards, minimap, timeline, the tree), the workflow editor
and its run bar, BENCH, the benchmarks page, HOST, the plan document,
the REPO strip and the run log, in the terminal and on the desktop's
canvases.

- **Canvases plot cells through the line bridge.** A canvas plots its
  cells one at a time and reads back what it plotted, so
  `zui_look::cell_lines::plot` and `write` draw one run into the cells
  they name at once, as setting a cell's symbol and `set_stringn` did
  (a wide symbol leaves the cell after it as setting a symbol does).
  Cells left to a front end that draws the canvas itself are
  `cell_lines::host`.
- **A paragraph's layout stays the terminal's.** A wrapped or scrolled
  paragraph is laid out by ratatui's own rules in a scratch grid and
  each row it wrote is drawn through the line bridge
  (`cell_lines::paragraph`), leaving unset what it left unset and the
  cells under a wide symbol as they were; words break where they
  always did. A cleared area is `frame::clear`.
- **The desktop's canvases fill through display lists.** Their boxes,
  wires and highlights are `zui_paint::solid` (one `Rect` item), their
  icons `Icon` items (`zui_paint::shapes`, one layer), and their text
  and fold chevrons the cell pen's (`zui_paint::cells`).
- **Screens are witnessed.** Before anything moved, every screen
  `crate::render` draws in the side views' test modules was recorded
  as a golden (`golden_tests::witness`, the first screen of each test,
  in `golden/side_views`), with the GRAPH tab at each zoom, folded,
  hosted, and the TIME tab; they pass unchanged. Later batches watch
  their modules the same way.

Batch 6 landed (q1219). Batch 7 moves the lists: the to-do drawer and
its fitting, the queue panel, the list drawers, the detail list, the
side lists' empty rows, the channel queue's work in flight, the list
bands and the desktop's panel lists, pinned rows and chevron turns.

- **A styled row is a ground and a paragraph.** A row lit on the hover
  fill lays its look over its cells, symbols kept, as a styled
  paragraph did, then draws its line (`cell_lines::paragraph_on`).
- **A list's held cells are its data.** The desktop's panel lists hold
  the cells their views drew, which a selection or a chevron's turn
  changes before the brush paints them (`PanelList::held_mut`); that is
  data, not painting.
- The chat's minimum height and the docked lists' shrinking
  (`chat_floor`, `small_window`) are unchanged, and the screens of the
  lists' test modules were witnessed as goldens (`golden/lists`)
  before anything moved; screens that show the clock are left out.

Batch 7 landed (q1221). Batch 9 moves the popups and cards: the popup
card every hover card, member card and context card draws in, the
footer and its notice, the ATTACHED box, the context ring's room, the
SWARM tab's canvas and strip, and on the desktop the context ring's
share and the popups' layer.

- **A popup card is a covering box with its edges and lines.** Its
  fill covers what was under it, its edges are the popup's characters
  (the hosted ones a pixel front end rounds) written in the card's
  border colour, and its lines are a paragraph inside, scrolled as
  before. The thumb beside long cards is still the terminal's
  scrollbar arithmetic, as the chrome's is.
- **Goldens skip the clock.** A witnessed screen that shows the time of
  day or a time since a fixed moment is not recorded or compared: the
  minute it was drawn in is not the design's.

Batch 9 landed (q1222). Batch 10 moves the chat: the chat panel's rows,
prose, avatars, copy buttons, links, waiting line and the row below,
the input box and its ring, the channel welcome, the hosted chat and
panel views and the selection in the terminal; on the desktop the
native chat's blocks, code boxes, quotes and rules, fold rows, avatars,
links, the input, selections, attachments and plan card, the caret,
a notice's ground and a status line's slide.

- **The scan reads every file.** `zui_only` read no further than a
  `#[cfg(test)] mod tests;` line, and missed a ratatui widget drawn with
  `Widget::render`; now only an inline `mod tests {` ends a file, and
  naming `Widget` or `StatefulWidget` counts as painting. The files that
  turned up went on the allowlist under their batches (the popup's thumb
  under 11, the close-out).
- **The window's own pixel pieces fill through display lists.** A box
  given by its corners in RGBA bytes is one `Rect` item
  (`zui_paint::rgba_box`, `rgba_quad` for one put under what is
  painted already); its corners go on the pixels whose centres they
  hold first, as a quad's do. An icon is an `Icon` item on the square a
  stamped icon took (`zui_paint::icon`).
- **A packed cell is the backend's.** The chat's prose packs a run of
  text into fewer cells than its characters, for a front end that sets
  it in its own face; `cell_lines::pack` writes such a cell, and
  `cell_lines::paste` lays a view drawn in a grid of its own into the
  screen's. A selection patches a cell's look
  (`selected_cell_style`), as a styled row's ground does.
- **A thumbnail is a picture quad.** The chat's thumbnails keep their
  pixels in the atlas they fill themselves, as the overview's do; the
  quad that shows them is the backend's (`chat/attach/picture.rs`).
- **What nothing drew is gone.** `ToolCard`, `InputField`,
  `DiffView::render` and `Message::render` had no caller.
- The chat's terminal screens were witnessed first (`golden/chat`); a
  screen that hangs on a timer (`big_paste`) is not watched. The native
  chat's pixels were pinned first in `chat-*.png` (code, attachments,
  pointer, selection and a jump's flash, steps and a row's copy, the
  input), its messages sent at a fixed moment.

Batch 10 landed (q1240). Batch 8's first part gives zui a minimum
width:

- **A minimum width gives way to the room.** `Declarations::min_width`
  widens a hugging box, as CSS's `min-width` does, but never past the
  room its parent gives it, down to its content's width: a menu on a
  narrow screen falls back to its words. The kit's `menu` rule takes
  `size.menu-min-width`; the aura theme sets it to
  `aura_ui::design::MENU_MIN_WIDTH` and the frame in cells (the desktop
  in pixels), and the context menu's box is laid out through zui
  (`menu::layout::box_size`). The spacing (`fit.rs`) is unchanged.

Batch 8's second part moves the rest of the menus and dialogs: the
context menu, the dropdown and the power menu (`components::menu`), the
dialog's frame, body, status and close button (`components::modal`), the
emptied screen behind a dialog, the `/` and `@` menus, the CONTEXT
panel, the image viewer and the desktop's menu card.

- **A box with words on its border.** `zui_look::frame::draw_titled`
  draws a box with a title from the left end of its top border and words
  at the right end of its top and bottom borders, placed and cut as a
  terminal's bordered block placed its titles. `cell_lines::ground` lays
  a look over cells and keeps their symbols: the menu's lit row running
  over its frame's sides, a dialog's fill.
- **One card for menus and popups.** A menu draws the popup card
  (`popup::draw_card`), its rows through the line bridge; the `/` and
  `@` menus are a dialog-bordered box (`draw_popup_menu`). The emptied
  screen is a box in the background colour.
- **The menus and dialogs keep their modules.** The kit's `menu` and
  `modal` components are not swapped in whole: their nodes don't give
  the terminal's cells exactly. What draws each moved onto the bridge,
  and the goldens decide what is the same. RUS511's spacing
  (`look::PAD`, `MARK_GAP`, `MIN_WIDTH`, `fit.rs`) and its tests are
  unchanged.
- **The desktop's card is two boxes.** `paint/menu_card.rs` paints the
  card's border and fill and the lit band as display list boxes
  (`zui_paint::rgba_quads`); its geometry and hit-testing are as before.
- **A dialog's scrollbar waits for batch 11.** It moved to
  `modal/scroll.rs`, still the terminal's scrollbar widget, on the
  allowlist beside the popup's thumb under batch 11.
- **Goldens of what was open.** The cell goldens watch a second thing:
  in the test modules that open menus and dialogs, the first screen
  with one open (`golden/menus`, 80 screens), noted by the renderer as
  it draws a menu or a dialog. The desktop's card is pinned in pixel
  goldens cut to the cards (`golden::check_crop`): a channel's menu at
  rest, its submenu open with its row lit, and a text menu's row that
  does nothing.

Batch 4b landed the terminal's panel chrome on zui:

- **Bridge pieces every terminal batch uses.** A border runs along the
  sides a rule names (`Sides`, `Declarations::border_sides`); the cell
  painter draws each side as box-drawing lines merged into what a cell
  holds (ratatui's exact strategy), so corners and joints (`┌ ├ ┬ ┼`)
  come out of the merge; a side's end that lands on a line stops there
  and joins it, and a line 2 wide is heavy and lies over what is there
  (the scrollbar's thumb). Rich text (`Content::Rich`, `Run`, `Marks`,
  `Item::Runs`) carries the look a line's data gives it. The line bridge
  (`aura_ui_widgets::zui_look::lines`) turns ratatui `Line`s into runs and
  places them on their rows; `TermColors::color` gives every terminal
  colour (named, indexed, `Reset`) a zui colour of its own, so cells
  paint back exactly. A filled box covers its cells, as `Clear` did.
- **The chrome as nodes.** `renderer/chrome/` holds the logic (`Body`,
  the scrollbar's track and thumb math) in its root, `view.rs` (the
  panel frame `PanelBox`, rules between parts, joints, the scrollbar),
  `style.rs` (its rules over the aura theme's colours) and `scene.rs`
  (placed nodes over cells, rendered and painted into the frame). The
  header bar (`header/view.rs`) and the tabs (`tabs/view.rs`) place their
  frame, dividers, labels, buttons, info and accent the same way;
  `header/draw.rs` and `tabs/draw.rs` are gone. `app_header`, `plan_bar`,
  `review_bar`, `view.rs`'s `draw_lines` and `swarm`'s frame draw
  through it, and every panel that drew a ratatui `Block` draws a
  `PanelBox`.
- **The accent is kit `Tabs`'.** `zui_kit::TabsAccent` and `AccentSpan`
  (the accent in tab-index space on a `Transition` of its left edge, on
  the standard motion) replace `aura-ui-widgets`' `TabSwipe`, which is
  deleted; `TabsState` keeps one. The terminal and the desktop light
  each tab over the share the accent covers, as before.
- **Dividers drag on `Drag`.** The desktop's pointer holds a
  `zui_kit::DividerState` while a divider is dragged and moves its edge
  by each `Moved`; the splits come out as before.
- Cell goldens recorded before (`aura-ui-terminal/src/app/tests/golden`:
  bars at rest and mid-swipe in every tab style, borders on and off,
  hosted bodies, the plan and review bars) pass after; a blank cell's
  foreground colour, which no terminal shows, is left out of them.

Batch 8 has begun with the dialogs that make or change something:
zui-kit's `modal` is the one form dialog (title, field rows, error lines,
Cancel and Confirm, focus order, keys and validation; a field's text
stays its owner's). In the terminal app every search row's `+` (new
channel, project, permanent agent, workflow and vault secret) and the
channel form's edit open through it (`app/form_modal`), its body painted
by the cell painter inside the ratatui frame, which batch 8 still swaps.

Batch 8 landed together with batch 11, merged with main through
`aura/zui-land-batches-8-and-11-rus587`: their own entries (q1272 and
q1283) no longer merged once the context menu at the pointer (q1265)
and Send Now's words in the content face (q1261) were on main. Batch 11
closes the migration:

- **One scrollbar.** `components::scrollbar` (the chrome's thumb
  arithmetic and a heavy thumb over an optional light track, as display
  list lines) is the panels', the popup card's and the dialog's; the
  terminal's scrollbar widget is gone. Each keeps its colours.
- **Regions instead of marks.** The cell tags for content-face words,
  centred icons and held shimmers are taken out of a frame as
  `CellRun`s (`zui_look::regions::collect`) on every path a frame
  travels (the live frame, the lifted popups, a panel list's own
  buffer, a row the native chat lays in cells); the desktop's brush
  reads the runs, and the row cache keys on them. `ICON_MARK` and
  `SHIMMER_MARK` are private to `aura-ui-widgets`.
- **The app's own motion is gone.** `FoldMotion`, `fold_progress` and
  `jump_flash_strength` gave way to zui's `Transition` and `Flash` on
  `FOLD_MOTION`; the popup's edges no longer go through ratatui's border
  set, and a fade over drawn cells is `cells::fade`.
- **The allowlist is empty**, and `docs/design-system.md` is rewritten
  around zui.
- **A buffer's cells are restyled through zui too.** A lit button, a
  hovered slot, a link's underline, a selection and a jump's flash lay
  their look over cells with `cell_lines::ground`, and the `zui_only`
  scan counts a buffer's `set_style` as painting. Words whose colour is
  settled take the content face with `in_content_face`.
- **Goldens trimmed by one rule:** each watched test module keeps one
  witnessed screen, its first test's by name (named goldens are kept
  whole). The cell goldens went from about 12 MB in 595 files to
  3.6 MB in 166; `the_witnessed_goldens_keep_one_screen_per_module`
  enforces it and `AURA_TRIM_GOLDENS=1` applies it.

## 8. Decisions

These were open; each is the conventional choice, and can be changed.

- **zui is a standalone project under `repos/`** using only the standard
  library, not a crate of the harness workspace.
- **The style language is typed Rust.** No CSS text parser for now; one
  can be added over the same `StyleSheet` later.
- **One display list for every backend; layout in abstract units.** zui
  has no wgpu dependency. The desktop keeps its quad renderer through a
  painter adapter; a reference wgpu renderer for other projects is a
  later, optional crate (`zui-wgpu`).
- **Time is always passed in.** zui never reads a clock, so every motion
  is testable and replayable.
- **Components are types with associated functions, not objects.** State
  lives with the app (in its model), so the terminal UI's existing state
  can hold zui component states without a retained widget tree.
- **Extension is by `Specialize`, not trait objects or macros.** A
  specialised component is a distinct type with the base's logic and
  view reused, checked at compile time.
- **The terminal keeps working throughout.** Components get a cell
  presentation through the same display list, so the CLI and the desktop
  share each component's logic and look.
- **Keys are strings.** Easy to read in tests and logs; a frame's
  hundreds of keys cost little next to text shaping.
- **A node can be placed** (`Node::place`). The window's pieces sit on
  whole pixels their logic works out (box edges rounded one by one, a
  title centred on the bar but kept in its room, a fitted image, a
  scrolled row of slots), which flex can't reproduce to the pixel. A
  placed rectangle is a dynamic value, as an offset is, so a node still
  carries no design size; flex stays wherever it gives the same pixels.
- **Text alignment is a style property** (`text_align`, inherited), not
  part of a type token, as CSS's `text-align` is apart from `font`.
- **An app's components keep their modules.** The title bar stays
  `tab_bar`, the lightbox `viewer/lightbox`, the overview
  `shell/overview`, each with its logic in its root and `view.rs` and
  `style.rs` beside it, rather than moving to `components/<name>/`; the
  shell, router and pointer code that use them don't change.
- **The window's components hit-test with their layout logic.** The
  view puts a keyed hit region on everything a click picks, and a test
  keeps the frame's hits equal to the layout's (`Layout::hit`,
  `Row::hit`), but the pointer asks the layout: it answers between
  frames, before anything is painted.
- **A lightbox closed while it opens turns round** from where it got
  to, as every zui `Presence` does, instead of jumping to open and
  fading from there. It is the one change of look batch 3 makes.
- **A node may carry a colour its data gives it** (`Node::tint`), for
  text whose colour is the app's report rather than the design: a
  panel's info in the colour of what it counts. Every design colour
  still comes from the theme; a tint is to colour what a placed
  rectangle is to size.
- **Terminal lines go through zui as runs placed on their rows.** A
  list's rows are laid out in cells by their builders already and drawn
  every frame, so the line bridge writes `Item::Runs` per row rather
  than laying a tree out; the chrome around them is nodes. A row
  builder's spans keep their looks as data (`Run`), as a tint does.
- **A run leaves what it doesn't set.** A run without a colour or
  backdrop takes what is under it: the node's colour on the GPU, the
  cell's own in a terminal, as ratatui patches a cell's style.
- **The scrollbar's thumb is a terminal's.** Its rows follow ratatui's
  scrollbar arithmetic (`chrome::view::thumb`), not `Scroll`'s pixel
  thumb, so the cells stay as they were.
- **A character's width is the backend's.** The text input's column
  logic takes a `fn(char) -> usize`, so a terminal measures East Asian
  wide characters as two cells with its own tables while zui stays on
  the standard library.
