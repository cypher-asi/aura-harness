# zui design

zui is a component framework for UIs drawn by a GPU or in a terminal.
A component's logic is kept apart from its look. zui has its own style
system (tokens, classes, variants, states and themes), one motion model
that every component moves by, shared behaviors that components attach
instead of writing them again, a small layout engine, a display list any
renderer can draw, and the standard components (`zui::kit`).

The AURA desktop app (`repos/aura-harness/crates/surface/aura-desktop`)
and the terminal UI it shares its state with are its first users. zui
itself knows nothing about them. The record of how the app moved onto
zui, batch by batch, is in `migration.md`.

This page covers the design: one crate (§1), the component model taken
from React (§2), the style flow taken from CSS (§3), the folder every
component follows (§4) and how zui stays fast (§5). It also covers
behaviors and motion (§6), layout and painting (§7), the refactor that
brought zui to this shape (§8), the decisions behind it (§9) and the
Aura theme (§10).

## 1. One crate

zui is **one crate, `zui`, at `repos/zui/`**. It is its own workspace
root, with its own `Cargo.lock`, `clippy.toml` (the harness's lint set),
`CHANGELOG.md` and `changelog.d/`, as `repos/aura-db` is. Harness crates
depend on it by path (`zui = { path = "../../../../zui" }`); zui never
depends on them. It uses only the standard library.
`tests/it/independence.rs` fails if the manifest names an aura crate or
any dependency.

| Module | What it holds |
|---|---|
| `geom`, `event` | Points, sizes, rectangles, colours; pointer, key and text events |
| `style` | Tokens, values, selectors, states, sheets, the cascade, themes |
| `motion` | `Easing`, `Lerp`, `Transition`, `MotionSpec`, `Presence`, `Expand`, `Flash` |
| `behavior` | `Interaction`, `Drag`, `Scroll`, `anchor::place`, `Focus` |
| `component` | `Component`, `Keyed`, `Cx`, `ViewCx`, `Node`, `Run`, `Specialize` |
| `layout`, `paint` | The flex layout and the `DisplayList` |
| `frame.rs` | `render`, which turns a node tree into a `Frame`, and `Frame` itself (both at the root: `zui::render`) |
| `kit` | The standard components, one folder each, the default theme (`kit::theme()`) and the Aura theme (`kit::aura::theme()`, §10) |

Everything a component needs is in the same crate, so an app takes one
dependency: `use zui::kit::{Button, ButtonProps}` beside
`use zui::{Component, Node}`.

The merge queue (`.aura/queue-check.sh`) checks a change under
`repos/zui/` with `cargo fmt --check` and zui's own build or test. It
also checks the harness crates that depend on zui. zui's changelog
fragments are filed under `Project::ZUI` (`aura changelog --project
zui`).

## 2. The component model

zui's components work like React components, with the differences Rust
and an immediate-mode renderer bring:

| React | zui |
|---|---|
| Props, passed down | `Component::Props`, borrowed by `update` and `view` |
| State (`useState`) | `Component::State: Default`. It lives in the app's model and `update` gets it as `&mut` |
| A callback prop (`onClick`) | `Component::Message`, which `update` returns to the owner |
| `render()`, a pure function of props and state | `Component::view(&Props, &State, &ViewCx) -> Node`, pure |
| `key` | `Key`, on the props (`Keyed`) and on the node; the frame finds bounds by it |
| Composition (`<Child/>` in a parent) | The parent's `view` calls `Child::view`, and its `update` calls `cx.forward::<Child>` |
| `props.children` | Slots. The component marks one with `Node::slot()` and the owner moves children in with `Node::fill_slot` |
| A higher-order component | `Specialize`: a new component made from a base component |
| Effects and timers | None. Time is passed in (`Cx::now`), and motion is a value of the state |

```mermaid
flowchart LR
  E[Event + Cx: now, bounds, frame] --> U[update: props, state] --> M[Message to the owner]
  U --> S[(State in the app's model)]
  S --> V[view: props, state] --> N[Node tree: classes, variants, states]
  N --> R[resolve against Theme] --> L[layout with TextMeasure] --> P[paint] --> D[DisplayList]
  D --> G[GPU quads] & C[terminal cells]
```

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

- **Props in.** Props are plain data with public fields and a
  constructor for the common case (`ButtonProps::label(key, "Copy")`).
  Props that carry a key implement `Keyed`, so a parent can forward
  events to the component without naming the key again.
- **State.** State holds only what the component remembers between
  events: an `Interaction`, a `Transition`, a caret. It is `Default`, so
  an owner holds `C::State` in its model and starts it with
  `Default::default()`. Nothing is cached in a component; there is no
  retained tree.
- **Update.** `update` is pure and is told everything it needs: the
  time (`Cx::now`), its last laid-out bounds (`Cx::bounds`), the theme
  (for motion timings, `Cx::motion`, `Cx::duration`) and the last frame
  (`Cx::frame`). It returns a message, or `None`, and never draws.
- **View.** `view` returns a `Node` tree of boxes, text, icons and
  images. A node carries a key, style classes, variants, interaction
  states and layout intent (row, column or stack; hug or fill). It has
  no field for a colour, size or duration; the theme supplies those. The
  only numbers it carries are dynamic ones (a progress share, a placed
  rectangle, a data tint) and the animated values behaviors produce
  (opacity, offset, scale, reveal).
- **Composition.** A parent's view embeds each child's view. Its
  update forwards events to each child at the bounds that child had in
  the last frame: `cx.forward::<IconButton>(&button, &mut state.close,
  event)`, which is `IconButton::update` at `cx.child(button.key())`.
- **Children.** A component that wraps content (a panel's body, a
  fold's body, a popup's card) marks where the content goes with
  `Node::slot()`. Its owner moves the content in:
  `Panel::view(&props, &state, cx).fill_slot([body])`. Content is moved,
  never cloned out of props. A component whose slot is hidden (a closed
  fold) leaves it out of its tree, and `fill_slot` then drops what it
  was given, so an owner that knows can skip building it.
- **Extension.** `Specialize` makes a component from a base component
  without copying it. It maps its props to the base's, adds state of its
  own (`Extra`), turns the base's messages into its own and may decorate
  the base's node (add classes or variants, or wrap it).
  `Specialized<S>` is then a `Component` like any other. `IconButton`
  is `Button` with the `icon-button` class, `CopyButton` is `Button` with
  a `Flash`, and `Tooltip` is `Popup` with a hover delay and the
  `tooltip` class.

`render(root, theme, area, measure)` resolves each node's style against
the theme, lays the tree out and paints it into a `DisplayList`. The
`Frame` it returns holds the list and the laid-out rectangle of every
keyed node, which hit-testing and the next update use.

## 3. The style flow

zui's styles work like CSS, written as typed Rust. There is no text
parser.

| CSS | zui |
|---|---|
| Custom properties (`--color-accent`) | Tokens: `COLOR_ACCENT` is `color.accent`; an app adds `Token::new("aura.color.plan")` |
| `.button` | `Selector::class(button::CLASS)` |
| `.button.large` | `.variant("large")` |
| `:hover`, `:focus`, `:disabled` | `.on(State::Hover)`, `Focused`, `Disabled`, `Pressed`, `Selected`, `Open`, `Done` |
| Specificity, then source order | (states named, variants named), then sheet order; a later rule wins a tie |
| Inherited properties | Text colour, type style and text alignment pass down to children |
| A component's stylesheet | Its `style.rs`: class constants and `rules()` |
| Theme files | A `Theme` is tokens plus a sheet; `Theme::extend` overrides tokens and appends rules |

- **Classes say what a node is.** Each component has one root class
  (`button`) and a class per part (`button-label`, `button-icon`). They
  are constants in its `style.rs`, which its view, its rules, its tests
  and an app's own rules all use.
- **Variants say which kind it is** (`small`, `large`, `primary`).
- **States say what is happening.** The view sets them from its
  `Interaction` (`.states(state.interaction.states())`) and its props
  (`.state(State::Disabled, props.disabled)`). The view never chooses
  a colour for a state; a rule does.
- **Values.** A declaration is `Value::Token(token)` or a literal. A
  token the theme lacks, or one of the wrong kind, resolves to the
  property's fallback. `Theme::check` lists every such reference, so a
  test can require that a sheet names only tokens that exist.
- **The cascade.** A rule sets any subset of: fill, text colour, border
  and its sides, radius, padding, gap, width, minimum width, height, type
  style, text alignment, opacity, shadow and transition. A node's
  declarations are the rules matching its classes, variants and states,
  laid over each other from least to most specific. The sheet keeps its
  rules in that order, so resolving a node is one pass with no sorting.
- **Themes.** Day, night and the palettes are token swaps over one sheet.
  An app's look is its rules laid over the kit's: `kit::theme()` is the
  kit's tokens and every component's `rules()`, in the order of
  `kit::RULES`, bases before the components built on them.

## 4. The component folder

Every component, in the kit or in an app, has the same layout:

```
kit/<name>/
  mod.rs     docs; props, state and messages; the component type and its
             `impl Component`, whose update holds the logic and whose
             view calls `view::view`
  view.rs    the pure view: `pub(super) fn view(props, state, cx) -> Node`
             (a specialisation has `decorate` here instead)
  style.rs   `CLASS` and the part classes as constants, and
             `pub fn rules() -> StyleSheet`
  tests.rs   the logic driven by events, and the view's classes and
             states, with no renderer
  <concern>.rs   optional: a helper named for what it does, such as
             modal's `field.rs` and `update.rs`, tabs' `accent.rs` and
             text_input's `line.rs`
```

The rules for these files:

- `mod.rs` is the component's public face. Its doc comment says what the
  component is, which keys and pointer events it takes, and which rules
  style it.
- `view.rs` reads its props, its state and `cx.now`, and nothing else.
  Class names come from `style.rs`; there are no string literals for
  classes.
- `style.rs` names tokens, never literal colours or sizes, so a theme can
  restyle the component completely.
- The folder's public items are re-exported from `kit` (`zui::kit::Button`).
  Helpers stay `pub(super)` or private.
- Each file stays well under the repo's 500-line limit, and each function
  under 50 lines. A big component is split by concern, never by size
  alone.

A short example, the button:

```rust
// kit/button/style.rs
pub const CLASS: &str = "button";
pub const LABEL: &str = "button-label";
pub const ICON: &str = "button-icon";

pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class(CLASS), D::new().text(COLOR_TEXT_MUTED).padding_x(SPACE_S))
        .rule(S::class(CLASS).on(State::Hover), D::new().fill(COLOR_SURFACE_HOVER))
        .rule(S::class(CLASS).on(State::Disabled), D::new().text(COLOR_TEXT_FAINT))
}

// kit/button/mod.rs
pub struct ButtonProps { pub key: Key, pub label: Option<String>, pub disabled: bool, /* ... */ }
impl Keyed for ButtonProps { fn key(&self) -> &Key { &self.key } }
pub enum ButtonMessage { Pressed }
pub struct Button;

impl Component for Button {
    type Props = ButtonProps;
    type State = Interaction;
    type Message = ButtonMessage;

    fn update(props: &ButtonProps, state: &mut Interaction, event: &Event, cx: &Cx<'_>)
        -> Option<ButtonMessage> {
        state.set_disabled(props.disabled);
        state.handle(event, cx.bounds).map(|_| ButtonMessage::Pressed)
    }

    fn view(props: &ButtonProps, state: &Interaction, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}

// kit/button/view.rs
pub(super) fn view(props: &ButtonProps, state: &Interaction, _cx: &ViewCx<'_>) -> Node {
    Node::row()
        .key(props.key.clone())
        .class(style::CLASS)
        .states(state.states())
        .state(State::Disabled, props.disabled)
        .hit(Cursor::Pointer)
        .children(props.label.as_deref().map(|l| Node::text(l).class(style::LABEL)))
}
```

An owner holds `Interaction` in its model, calls
`cx.forward::<Button>(&props, &mut model.copy, &event)` from its update,
and places `Button::view(&props, &model.copy, cx)` in its view.

## 5. Performance

zui builds a new node tree every frame, as an immediate-mode UI does,
so the per-frame path is kept cheap:

- **No reconciliation.** There is no virtual DOM to diff. A view's tree
  is small, owned data, and building it costs less than diffing it would.
  A backend that wants to skip work compares frames: `Frame` and
  `DisplayList` are `PartialEq`, and the desktop's row cache keys on
  what it painted.
- **Cheap keys.** `Key` is an `Arc<str>`, so cloning a key into a node
  or a frame's bounds map bumps a reference count instead of
  allocating.
- **Children are moved.** Slots take their content by value, so no
  subtree is cloned out of props.
- **Style without allocation.** The sheet keeps its rules in cascade
  order and indexes them by class. Resolving a node with one class looks
  only at that class's rules; a node with several walks the ordered
  rules once. Neither allocates or sorts. A theme is built once per
  palette and kept by the app, never rebuilt per frame.
- **Layout in two passes.** Sizes are measured bottom-up, then the tree
  is arranged top-down. Each node is visited once per pass, and text is
  measured once per node.
- **No boxed iteration.** `Node::walk` goes depth-first with one stack,
  and `layout::shown_text` borrows unless the style capitalises the
  text.
- **Views borrow.** Views take props and state by reference and clone
  only the strings the node keeps.

## 6. Behaviors and the one way to animate

Components attach behaviors as fields of their state and call them from
`update` and `view`; none writes its own.

**Motion** (`zui::motion`) is the one way anything moves:

- `Easing`: `Linear`, `CubicOut`, `CubicIn` and `CubicInOut`, each with
  its inverse.
- `Lerp`: how a value moves between two others (`f32`, `Point`, `Size`,
  `Rect`, `Color`).
- `Transition<T: Lerp>`: from, to, a start instant, a duration and an
  easing, with `value(now)`, `progress(now)`, `running(now)` and
  `retarget(to, now)`. When it is turned back toward where it came
  from, it runs the same curve backwards from where it had got to,
  through the easing's inverse, so it neither jumps nor restarts.
- `MotionSpec`: a duration and an easing read from tokens. The standard
  one is 150 ms on cubic ease-out.
- `Presence` (enter and exit, reversible mid-flight), `Expand` (collapse
  and expand; its `fraction` is the node's `reveal`) and `Flash` (hold,
  then fade).

**Behaviors** (`zui::behavior`):

- `Interaction` tracks hover, press, focus, disabled and selected. It
  takes pointer and key events against the component's bounds, yields
  the style `StateSet`, and reports `Activated` on a release inside or on
  Enter or Space.
- `Drag`: a press, a threshold, deltas and an optional axis lock.
- `Scroll`: the offset, viewport and content, wheel steps, clamping,
  scroll-into-view, the scrollbar thumb and optional smooth motion.
- `anchor::place` puts a popup beside an anchor, flipped and shifted to
  stay on screen.
- `Focus`: the focus order, next and previous, wrapping round.

## 7. Layout and painting

Layout works in abstract units, so one engine serves both pixels
(desktop) and cells (terminal). It is a small flex model:

- `Row`, `Column` and `Stack`.
- `Hug`, `Fill(weight)` or `Share(fraction)` sizes, with width and height
  from style when a rule sets them.
- Padding and gap from style, `Justify` on the main axis and `Align` on
  the cross axis.
- `reveal`, which scales a node's height and clips it.
- `Node::place`, which puts a node at a rectangle from its parent's
  corner, out of the flow, as CSS's absolute position does.

Text is measured through `TextMeasure`, which the backend provides;
`MonoMeasure` measures a monospace grid.

`paint` walks the laid-out tree into a `DisplayList` of rectangles, text
and rich runs, icons, images, clip and layer pushes and pops, and keyed
hit regions. `DisplayList::hit(point)` finds the topmost region. A
backend draws the list: the desktop as quads, the terminal as cells.

## 8. The refactor to one crate

zui was two crates, `zui` (the core) and `zui-kit` (the components).
They were merged in three phases, each landed through the merge queue
before the next started. Each phase kept the app's behaviour and look
unchanged: the harness's pixel and cell goldens pass untouched, and so
do zui's and the dependent crates' fmt, clippy and tests.

Status: all three phases have landed (phase 1 as q1480, phase 2 as
q1484, phase 3 after them).

1. **One crate.** `repos/zui` became one package (`src/`, `tests/it/`).
   zui-kit's components moved to `src/kit/<name>/` and its theme to
   `src/kit/theme.rs`, exposed as `zui::kit` and `zui::kit::theme()`.
   The four harness crates (`aura-ui`, `aura-ui-widgets`,
   `aura-ui-terminal`, `aura-desktop`) dropped `zui-kit`, and
   `zui_kit::` became `zui::kit::`. The harness's `Cargo.lock`, the
   queue-check tests, `docs/monorepo.md` §10.7a and the design docs
   followed. This page replaced the migration plan, which moved to
   `migration.md`.
2. **The component model and style flow** in the core. `Keyed` and
   `Cx::forward` added composition, and `Node::slot` and
   `Node::fill_slot` added children. The sheet now keeps its rules in
   cascade order with a class index. `Key` became an `Arc<str>`,
   `Node::walk` stopped boxing, `shown_text` borrows, and `render` and
   `Frame` moved to `frame.rs`.
3. **Every component on the folder of §4.** Class names became
   constants in each `style.rs`, and every component has a `view.rs`.
   Panel, Collapsible and Popup take their children through slots.
   Composite components forward events with `Cx::forward`. Modal's
   field types moved to `field.rs` and its key and pointer handling to
   `update.rs`. Nothing remains of the two-crate layout.

## 9. Decisions

Each of these was an open choice. Each is the simple, conventional
option, and any of them can be changed later.

- **One crate, with the kit as a module.** The kit is `zui::kit`, not
  the crate root, so a component's name never clashes with a core type
  (`zui::event::Button` beside `zui::kit::Button`). Core and kit change
  together, and the dependents take one path.
- **zui is a standalone project under `repos/`** that uses only the
  standard library. It is not a crate of the harness workspace, so it
  never inherits `workspace-hack`.
- **Components are types with associated functions, not objects.**
  State lives with the app, so there is no retained widget tree and no
  diffing; see §5.
- **Children go into slots, not props.** Moving the owner's nodes in
  keeps `view` borrowing its props without cloning subtrees. A
  component has one slot; one that needs two places takes the second
  as a keyed child of its own tree.
- **Forwarding goes by key.** `Cx::forward` finds a child's bounds by
  the key its props carry, so a parent never computes a child's
  rectangle itself.
- **Class names are constants of the component's `style.rs`.** An app's
  rules use the same constants, so renaming a class is a compile error,
  not a silent miss. Classes stay `&'static str`, which needs no
  allocation and is easy to read in tests.
- **Extension is by `Specialize`, not trait objects or macros.** A
  specialised component is a distinct type that reuses the base's logic
  and view, checked at compile time.
- **The style language is typed Rust.** There is no CSS text parser; one
  can be added over the same `StyleSheet` later.
- **One display list for every backend, and layout in abstract units.**
  zui has no GPU dependency. The desktop paints the list through its quad
  renderer, and the terminal paints it as cells.
- **Time is always passed in.** zui never reads a clock, so every motion
  can be tested and replayed.
- **Keys are strings, shared.** They are easy to read in tests and logs,
  and an `Arc<str>` makes them cheap to clone.
- **The Aura theme lives in zui, as `zui::kit::aura`.** It is the
  style guide (`styleguide.md`) as tokens, so the app, the website and
  any other front end take Aura's look from one place. `kit::theme()`
  stays a neutral fallback for apps that are not Aura. The Aura theme
  is tokens over the kit's rules and adds no rules of its own; the
  app's own components keep their rules in their `style.rs`.
- **Text in a node is an owned `String`.** A view allocates the words it
  shows. Using `Cow<'static, str>` for fixed labels is a follow-up, to
  take only if a profile shows it is worth the wider API.

## 10. The Aura theme

`zui::kit::aura` is the AURA app's look, taken from `styleguide.md`:

| File | What it holds |
|---|---|
| `kit/aura/palette.rs` | The night palette (`cyber`) as constants named as the guide names them (`BACKGROUND` `#191919`, `ACCENT` `#01f4cb`, ...), and `Palette<C>`, the colour roles a palette fills. `Palette::roles()` is the one table from a role to its token; `Palette::tokens()` builds the colour tokens from it |
| `kit/aura/sizes.rs` | Spacing, corners, sizes, type and motion: in cells for the theme, `window_lengths(column)` and `type_scale(&TypeScale)` for a window that draws pixels, and the two faces, `FONT_MONO` (Geist Mono) and `FONT_SANS` (Inter) |
| `kit/aura/mod.rs` | `aura::tokens()` and `aura::theme()`, the kit's sheet over Aura's tokens, named `aura` |

`Palette` is generic over its colour type, so a front end carries its
own colours through the same roles: the terminal fills a
`Palette<ratatui::style::Color>` from the aura theme's `ThemeColors`
and keeps each colour it set (`TermColors`), and the desktop fills a
`Palette` from its window palette. Neither has a role table of its own,
and the app's `cyber` palette (`aura-ui-widgets/src/themes/cyber.rs`)
takes its colours from the constants here, so each of Aura's colours is
written once.

The theme's type: labels, headings (in capitals) and code are set in
the interface face (`Family::Mono`, Geist Mono) at `type.label`; body
text in the body face (`Family::Sans`, Inter) at `type.ui`; prose in
Inter at `type.prose`. Every step is regular. In a terminal every step
is one cell and the face is the terminal's.

Spacing counts columns (`space.s` one, `space.m` two, `space.l` four);
buttons, popups and cards have 3 px corners (`RADIUS`), square in a
terminal, where a cell cannot be rounded. The motion is the guide's:
150 ms on cubic ease-out, a tooltip after 600 ms, a copy button's check
for 2 s.

### Where the terminal and the desktop disagreed

Before this theme each front end mapped the app's colours to zui's
tokens itself, and the two tables differed. The Aura theme takes the
style guide's value, or the desktop's where the guide is silent:

- **`color.surface`**: `#242424`, the guide's raised surface. The
  desktop had `#383838` (its selection fill). The title bar's front tab
  and the open overview box, which the guide fills with `selected`,
  now name `color.selection` instead of `color.surface`, so they keep
  `#383838`.
- **`color.selection`**: `#383838`, the guide's `selected` fill for a
  selected row. The desktop had the accent, which is the guide's
  `text-selection` (highlighted text), a different thing.
- **`color.on-selection`**: `#ffffff`, the guide's `text-strong` on a
  selected fill. The desktop had black, the ink of highlighted text on
  the accent.
- **`color.text`**: `#f2f2f2`, the guide's primary text. The terminal
  had silver `#b3b3b3`, which is the guide's secondary tier and is now
  its own token, `aura.color.text-secondary` (the terminal chrome's
  item gray uses it). Kit-styled text in the terminal (dialogs, forms,
  the billing page) reads `#f2f2f2` as a result, as the guide sets
  dialogs. The terminal's own buttons still light their words in the
  secondary tier under the pointer: the guide lists "a hovered
  button's words" as secondary (section 3), as the terminal's design
  system does (`design::button_hover`), so their look sets
  `color.text` to `text_secondary` over the same roles.
- **`color.warning`**: the accent; Aura has no amber. The desktop left
  the kit's amber.
- **`color.error`**: `#e06c75`. The desktop left the kit's red.
- **`type.body`**: Inter at the grid's size (`type.ui`), as the guide
  sets content. The desktop had Geist Mono at the label's size; no
  window piece drawn in pixels uses it.
- **`type.heading`**: Geist Mono at the label's size, in capitals. The
  desktop left the kit's one-unit size.
