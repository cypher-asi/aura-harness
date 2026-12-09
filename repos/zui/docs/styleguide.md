# Aura style guide

This page is the one reference for how Aura looks, for anything that wants
to look like the app: a zui theme, the aura.ai website, a slide. Every
value is one the app draws today. They are taken from the night palette
(`cyber`, the default) and the desktop window's sizes at its default 14 px
font. None of them is new. The CSS custom properties at the end
([Section 10](#10-css-custom-properties)) are the same tokens, ready to
copy.

Aura is a dark, quiet workspace. It uses graphite surfaces, panels
outlined by thin gray lines rather than filled or shadowed, five grays for
text, and one green accent for what is live, selected or needs the eye.
Nothing is bold, and nothing has a gradient or a shadow.

The zui theme that carries these values is `zui::kit::aura`
(`zui/src/kit/aura/`); the app's desktop and terminal both use it.
Code paths below are under `repos/aura-harness/crates/` unless they start
with `zui/`. The **Source** column names where each value lives, so the
style system's refactor can keep its tokens in step with them.

## 1. Surfaces

| Token | Value | Used for | Source |
|---|---|---|---|
| `color.bg` | `#191919` | The page: the window, every panel's inside, the screen around a dialog | `ui/aura-ui-widgets/src/themes/cyber.rs` `BLACK` → `ThemeColors::background` |
| `color.surface` | `#242424` | A raised surface: cards (the plan card), code boxes and inline code, the user's messages, notices, list cells | `cyber.rs` `DARK_GRAY` → `ThemeColors::surface` |
| `color.hover` | `#2e2e2e` | The fill under the pointer: rows, buttons, icon boxes, cards; inactive panel tabs | `cyber.rs` `GRAPHITE` → `ThemeColors::surface_hover` |
| `color.selected` | `#383838` | The selected list row, the front window tab, a focused dialog button | `cyber.rs` `SLATE` → `ThemeColors::selection` |
| `color.backdrop` | `#2c2c2c` | Behind the overview's window cards: `bg` mixed 60% toward `selected` | `surface/aura-desktop/src/shell/overview/compose.rs` |
| `color.scrim` | `rgba(0, 0, 0, 0.72)` | The image lightbox's backdrop | `surface/aura-desktop/src/viewer/lightbox/mod.rs` `BACKDROP_ALPHA` |

Panels are never filled a different gray from the page. A panel is the
page's `#191919` inside a 1 px `color.line` outline, and only cards, code
and hover or selected rows step up to the lighter grays.

## 2. Lines

| Token | Value | Used for | Source |
|---|---|---|---|
| `color.line` | `#5a5a5a` | Every panel border, the input box, rules, dividers, tree guides, code blocks, card borders, tab outlines at rest | `cyber.rs` `DIM_GRAY` → `ThemeColors::faint` |
| `color.line-menu` | `#808080` | A menu's or popup card's border, a step brighter than a panel's | `ThemeColors::muted`, STYLEGUIDE "Borders and Panels" |
| `color.line-accent` | `#01f4cb` | The outline of the tab a panel shows, and the front window tab's underline | `ThemeColors::success` |
| `border.width` | `1px` | Every line. It is one device stroke per 8 px of cell width, which is one CSS pixel at any display scale | `surface/aura-desktop/src/shapes/mod.rs` `light_stroke`; `ui/aura-ui/src/popup.rs` `BORDER_WIDTH` |

No panel is ever drawn as selected: the accent never outlines a panel,
only a tab.

## 3. Text

There are five grays, from brightest to faintest. Each has one job.

| Token | Value | Used for | Source |
|---|---|---|---|
| `color.text-strong` | `#ffffff` | The user's own words, text on a selected fill, the `AURA` brand | `cyber.rs` `WHITE` → `foreground`, `primary`, `on_selection` |
| `color.text` (primary) | `#f2f2f2` | What is read: chat replies, documents and dialogs opened over it, a panel's title, the label of the tab a panel shows | `cyber.rs` `LIGHT_GRAY` → `ThemeColors::text` |
| `color.text-secondary` | `#b3b3b3` | What is scanned: a list item's name or title, side panels' text, a hovered button's words | `cyber.rs` `SILVER` → `ThemeColors::list_primary` |
| `color.text-muted` | `#808080` | Meta: times, counts, ids, prompts, section headings, inactive tab labels, icons and buttons at rest | `cyber.rs` `GRAY` → `muted`, `secondary`, `list_secondary` |
| `color.text-faint` | `#5a5a5a` | Disabled words, the footer, finished items | `cyber.rs` `DIM_GRAY` → `ThemeColors::faint` |
| `color.text-title` | `#cccccc` | The title in the middle of the window's title bar: `text-strong` mixed 40% toward `text-muted` | `surface/aura-desktop/src/tab_bar/style.rs` `TITLE` |

`secondary` and `muted` in `ThemeColors` are the same gray (`#808080`).
In this guide "secondary" means the list tier, silver `#b3b3b3`.

## 4. Accent and states

| Token | Value | Used for | Source |
|---|---|---|---|
| `color.accent` | `#01f4cb` | Status glyphs, the shown tab's outline, a selected icon tab, a value that needs the eye, a link to an agent under the pointer, a primary dialog button's words | `cyber.rs` `CYAN` → `ThemeColors::success` |
| `color.on-accent` | `#191919` | Ink on an accent fill (a channel member's header bar, a focused primary button) | `surface/aura-desktop/src/grid.rs` `Palette::on_accent` (the page's `bg` at night) |
| `color.text-selection` | `#01f4cb` fill, `#000000` ink | Highlighted text: a drag, a double click, Ctrl+A; a history jump's flash | `ThemeColors::text_selection`, `cyber.rs` `JET` |
| `color.success` | `#01f4cb` | The same as the accent: ready, done, copied | `ThemeColors::success` |
| `color.warning` | `#01f4cb` | The same as the accent: waiting, the approval dialog's border. Aura has no amber | `ThemeColors::warning` |
| `color.error` | `#e06c75` | Failures only, as text. There is no error fill | `cyber.rs` `RED` → `ThemeColors::error` |
| `color.keyword` | `#cb01f4` | Keywords in highlighted code, and nothing else | `cyber.rs` `PURPLE` → `ThemeColors::syntax_keyword` |

Each state is drawn this way:

| State | Look | Source |
|---|---|---|
| Rest | Words in `text-muted`, no fill, no border on buttons and icon boxes | `zui/src/kit/button/style.rs` |
| Hover | Fill `hover` `#2e2e2e` with 3 px corners; words brighten to `text` (icons to `text-strong`). Hover changes the fill only, never the size | `button/style.rs`; `surface/aura-desktop/src/chrome/style.rs` |
| Active tab | A panel tab: its outline in `accent` and its label in `text`, while the others have `line` outlines and `text-muted` labels. A window tab: a `selected` fill with a 1 px `accent` underline | `chrome/style.rs`; `tab_bar/style.rs` |
| Selected row | Fill `selected` `#383838`, words `text-strong` | `ThemeColors::selection`, `on_selection` |
| Focus | No ring. A focused button's words go to `text`; a focused dialog button fills `selected`, and a focused primary one fills `accent` with `on-accent` ink. Text fields show a 2 px caret | `button/style.rs` `dialog_rules`; `surface/aura-desktop/src/paint/cursor.rs` |
| Disabled | Words in `text-faint` `#5a5a5a` | `button/style.rs`, `menu/style.rs` |
| Busy | An accent dot in a window tab's corner; an accent bar under a working tab | `tab_bar/style.rs` |
| Link | Its own colour, underlined under the pointer; an agent link turns `accent` too | `ui/aura-ui-widgets/src/design.rs` `link_style`, `agent_link_style` |

## 5. Spacing

The app lays out on a monospace grid. At the default 14 px font, a cell
is **8.4 px wide and 18 px tall** (0.6 em by 1.3 em, rows rounded to whole
pixels). Spacing is counted in cells, so the pixel values below are cells
at 14 px. The web column rounds them to whole pixels.

| Token | Cells | App px | Web px | Used for | Source |
|---|---|---|---|---|---|
| `space.0` | 0 | 0 | `0` | Flush | zui `space.xs` |
| `space.1` | ½ column | 4.2 | `4` | Half steps: the room around inline code in its box | `aura-desktop/src/theme.rs` `CODE_PAD_PX` |
| `space.2` | 1 column | 8.4 | `8` | A row's inset, a button's padding, the gap between buttons and between an icon and its label | `ui/aura-ui/src/design.rs` `ROW_INSET`, `BUTTON_GAP`, `ICON_GAP`; zui `space.s` |
| `space.3` | 1½ columns | 12.6 | `12` | A list's rows from the panel line | STYLEGUIDE "Padding" |
| `space.4` | 2 columns | 16.8 | `16` | A large button's padding | `ButtonSize::Large`; zui `space.m` |
| `space.5` | 2½ columns | 21 | `20` | Text and headings from a panel's side line | STYLEGUIDE "Padding" |
| `space.6` | 4 columns | 33.6 | `32` | Wide gaps | zui `space.l` |

Layout spacing:

| Token | Value | What it is | Source |
|---|---|---|---|
| `page.pad` | `6px` | The least clear space around the grid and above the title bar's boxes | `surface/aura-desktop/src/grid.rs` `PAD` |
| `page.gap` | `18px` | The window's edge to a panel's line: the pad, one blank column (`EDGE_INSET`) and half a border cell. It is the same at top and bottom | `grid.rs` `Metrics::top`; `ui/aura-ui-terminal/src/renderer/mod.rs` `EDGE_INSET` |
| `panel.gap` | `18px` | Line to line between two panels: one row stacked, one blank column plus two half border cells side by side (16.8 px) | `renderer/columns.rs` `GUTTER` |
| `size.row` | `18px` | One grid row: a heading, a single line of a panel | `aura-desktop/src/theme.rs` `cell_size` |
| `size.list-row` | `27px` | A single-line list item, 1.5 rows, with the text centred. A two-line item is 45 px (2.5 rows) | `aura-desktop/src/theme.rs` `LIST_ITEM_GAP_EM` |
| `size.control` | `28px` | The square of every icon button, and the height of tab boxes, title bar boxes and buttons with words | `ui/aura-ui/src/design.rs` `icon_button_side` |
| `size.icon` | `16px` | Icons: Carbon outlines, 1 px strokes, 6 px clear inside the 28 px square | `IconSize::pixels` |
| `size.titlebar` | `34px` | The window's title bar: `page.pad` plus `size.control` | `aura-desktop/src/tab_bar.rs` `height` |
| `size.menu-row` | `27px` | A menu's row, 1.5 rows, with half a row (9 px) of blank above the first row and below the last | `ui/aura-ui-widgets/src/components/menu/look.rs` `HOSTED_ROW_PITCH`, `HOSTED_PAD` |
| `size.menu-min` | 26 columns (218px) | The narrowest menu card | `design.rs` `MENU_MIN_WIDTH` + its frame |

## 6. Corners

| Token | Value | Used for | Source |
|---|---|---|---|
| `radius` | `3px` | Hover fills of buttons and icon boxes, popup and menu cards, cards, the inline code box | `ui/aura-ui/src/design.rs` `ICON_BUTTON_RADIUS`; `ui/aura-ui/src/popup.rs` `CORNER_RADIUS` |
| `radius.panel` | `4px` | A panel's outline: a rounded line corner half a cell wide | `aura-desktop/src/shapes/sketch.rs` `rounded_corner` |
| `radius.none` | `0` | The title bar's numbered window tabs | `tab_bar/style.rs` |

## 7. Type

| Token | Family | Size / line | Used for | Source |
|---|---|---|---|---|
| `font.mono` | **Geist Mono** (Regular; Bold is bundled but unused) | — | The grid: code, the terminal pane, tool output, meta, ids, paths, labels | `aura-desktop/src/theme.rs` `mono_family`, `assets/fonts/GeistMono-*.ttf` |
| `font.sans` | **Inter** (Regular; Medium, Bold and Italic are bundled) | — | Chat prose, and list items' names and titles (the "content face") | `theme.rs` `sans_family`, `assets/fonts/Inter-*.ttf` |
| `type.label` | Geist Mono | 12px / 1.2 | Tab labels, the title bar, panel titles, buttons, menus; in capitals for tabs and titles (`CHAT`, `TERMINAL`) | `tab_bar.rs` `label_size` (0.85 em), `text/mod.rs` `LABEL_LINE_EM` |
| `type.ui` | Geist Mono, or Inter for content | 14px / 18px | The grid, list rows, headings (in capitals, `text-muted`) | `theme.rs` `DEFAULT_FONT_SIZE`, `LINE_EM` |
| `type.prose` | Inter | 15.4px / 20px | Chat messages, which are a step larger than the grid | `theme.rs` `PROSE_EM` (1.1 em), `chat_line` |
| `type.code` | Geist Mono | 12px / 1.2 | A header's far-right count or fact (`128 LINES`) | `aura-desktop/src/zui_paint/mod.rs` `TYPE_CODE` |
| `type.time` | (as its line) | 0.8 em | A chat message's time beside the author | `aura-desktop/src/chat/header.rs` `TIME_EM` |

Weight is always regular (400). Nothing is bold: titles, headings, the
active tab and markdown strong are all regular. Italics appear only in
markdown emphasis. Hierarchy comes from the five grays, capitals and size,
not weight.

## 8. Motion

| Token | Value | Used for | Source |
|---|---|---|---|
| `duration.fold` | `150ms` | Every fold, tab swipe, slide and fade | `ui/aura-ui/src/design.rs` `FOLD`, `FOLD_MOTION` |
| `easing.standard` | cubic ease-out, `cubic-bezier(0.33, 1, 0.68, 1)` | The one curve. It turns back from where it is if reversed mid-way | `design.rs` `FOLD_MOTION` |
| `duration.tooltip-delay` | `600ms` | Hover before a tooltip (four folds) | `zui/src/kit/aura/sizes.rs` `TOOLTIP_DELAY` |
| `duration.copied` | `2s` | A copy button shows its check | `design.rs` `COPIED_FLASH` |

Only colour, fills and positions animate. Nothing bounces.

## 9. Panel layout

The window is one page of outlined panels on `#191919`, with 18 px between
the lines and from the window's edges:

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ AURA  [1][2] +            name of the front tab             ≡   _  □  ⏻     │ 34px title bar
│                                                                              │
│  ╭───────────────────╮  ╭──────────────────────────────╮  ╭───────────────╮  │
│  │CHN│PRJ│AGT│FLW│▢▢▢│  │ CHAT │ TERMINAL        info  │  │KERNEL│MEMBERS…│  │ tab bars
│  │───────────────────│  │──────────────────────────────│  │───────────────│  │
│  │ search            │  │                              │  │ list          │  │
│  │ list              │  │   chat (prose, 15.4 / 20)    │  ╰───────────────╯  │
│  │                   │  │                              │  ╭───────────────╮  │
│  │                   │  │──────────────────────────────│  │FILES│REPO│… ▢ │  │
│  │                   │  │ input box                    │  │ list          │  │
│  ╰───────────────────╯  ╰──────────────────────────────╯  ╰───────────────╯  │
│   dock icons               footer: model, context ring      notice           │ footer lane
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Title bar** (34 px): the `AURA` brand in `text-strong`, the numbered
  window tabs (the front one on `selected`, underlined in the accent),
  `+`, the front tab's name in the middle in `text-title`, then the
  hamburger that shows or hides the right column, and the window buttons.
  It draws no outline.
- **Left panel**, the agents column (24% of the width, or wherever the
  user drags it): a tab bar with CHANNELS, PROJECTS, AGENTS and FLOWS,
  then icon tabs (ARCHIVE, INTEGRATIONS, BENCH). Under it is the shown
  tab's list, with its search row first.
- **Center**, the chat (it fills the rest and keeps at least 30 columns):
  a tab bar with CHAT and TERMINAL and an info cell at the right, the
  conversation full-bleed down to the input box, and the input box in
  the same outline at the bottom.
- **Right column** (24% of the width; 35% with no left panel; at least 42
  columns on the desktop; it slides in and out over 150 ms). It holds two
  stacked panels: the Kernel panel (KERNEL, MEMBERS, POLICIES, INBOX,
  MEMORY) and the side panel (FILES, REPO, TRACE, TASKS, then icon tabs
  and the `*` and expand buttons).
- **Tab bars** sit at the top of each panel, inside its outline. The tab
  boxes are 28 px tall and labelled in 12 px capitals with a column of
  padding each side. Each is outlined in `line`, and the shown one in
  `accent` (the accent swipes to a new tab over 150 ms). A rule in
  `line` separates the bar from the body.
- **Bodies**: text and headings start 20 px in from the side lines.
  Lists start 12 px in and their hover and selected fills run line to
  line. Rows are 27 px.
- **Footer lane**, one row under the panels: the dock's icons under the
  left panel, the footer (model, context ring) under the chat, notices
  under the right column. The left panel and right column end level with
  the input box.

Code: `ui/aura-ui-terminal/src/renderer/columns.rs` (columns, gutter,
widths), `renderer/mod.rs` (edge inset, footer), `aura-desktop/src/chrome/`
(panel bars and tabs), `aura-desktop/src/tab_bar/` (title bar), and
`ui/aura-ui-terminal/STYLEGUIDE.md` ("Borders and Panels", "Panel
Headers", "The Desktop Window").

## 10. CSS custom properties

Copy as-is. Load Inter and Geist Mono (both are under the SIL Open Font
License) or keep the fallbacks.

```css
:root {
  color-scheme: dark;

  /* Surfaces */
  --aura-bg: #191919;
  --aura-surface: #242424;
  --aura-hover: #2e2e2e;
  --aura-selected: #383838;
  --aura-backdrop: #2c2c2c;
  --aura-scrim: rgba(0, 0, 0, 0.72);

  /* Lines */
  --aura-line: #5a5a5a;
  --aura-line-menu: #808080;
  --aura-line-accent: #01f4cb;
  --aura-border-width: 1px;

  /* Text, brightest to faintest */
  --aura-text-strong: #ffffff;
  --aura-text: #f2f2f2;
  --aura-text-secondary: #b3b3b3;
  --aura-text-muted: #808080;
  --aura-text-faint: #5a5a5a;
  --aura-text-title: #cccccc;

  /* Accent and states */
  --aura-accent: #01f4cb;
  --aura-on-accent: #191919;
  --aura-selection-bg: #01f4cb;
  --aura-selection-fg: #000000;
  --aura-success: #01f4cb;
  --aura-warning: #01f4cb;
  --aura-error: #e06c75;
  --aura-keyword: #cb01f4;

  /* Type */
  --aura-font-mono: "Geist Mono", ui-monospace, "SF Mono", Menlo, Consolas, monospace;
  --aura-font-sans: "Inter", system-ui, -apple-system, "Segoe UI", sans-serif;
  --aura-weight: 400;
  --aura-text-label: 12px;
  --aura-leading-label: 1.2;
  --aura-text-ui: 14px;
  --aura-leading-ui: 18px;
  --aura-text-prose: 15.4px;
  --aura-leading-prose: 20px;

  /* Spacing */
  --aura-space-0: 0;
  --aura-space-1: 4px;
  --aura-space-2: 8px;
  --aura-space-3: 12px;
  --aura-space-4: 16px;
  --aura-space-5: 20px;
  --aura-space-6: 32px;
  --aura-page-pad: 6px;
  --aura-page-gap: 18px;
  --aura-panel-gap: 18px;
  --aura-panel-pad-x: 20px;
  --aura-list-pad-x: 12px;

  /* Sizes */
  --aura-row: 18px;
  --aura-list-row: 27px;
  --aura-control: 28px;
  --aura-icon: 16px;
  --aura-titlebar: 34px;

  /* Corners */
  --aura-radius: 3px;
  --aura-radius-panel: 4px;

  /* Motion */
  --aura-duration: 150ms;
  --aura-ease: cubic-bezier(0.33, 1, 0.68, 1);
  --aura-tooltip-delay: 600ms;
}

body {
  margin: 0;
  background: var(--aura-bg);
  color: var(--aura-text);
  font: var(--aura-weight) var(--aura-text-ui) / var(--aura-leading-ui) var(--aura-font-sans);
}

/* A panel: the page's gray in a thin line, never a fill or a shadow. */
.aura-panel {
  background: var(--aura-bg);
  border: var(--aura-border-width) solid var(--aura-line);
  border-radius: var(--aura-radius-panel);
}
```

On the web, a keyboard focus ring is needed where the app has none. Use
`outline: var(--aura-border-width) solid var(--aura-accent)` with a 2px
offset, the same stroke the app outlines the shown tab with.

## 11. Where the app is inconsistent

Where two places disagree, this guide takes the value the app uses most:

1. **`color.surface` in the two zui themes.** The terminal's zui theme
   sets it from `ThemeColors::surface` (`#242424`). The desktop's
   (`aura-desktop/src/zui_paint/mod.rs` `colors`) sets it from
   `Palette::selection` (`#383838`). The guide takes `#242424`, the theme
   field every card, code box and message fill uses. `#383838` stays the
   selected fill.
2. **`color.selection`.** The terminal's zui theme sets it to slate
   `#383838` (a selected row). The desktop's sets it to the accent, the
   text-highlight fill. The guide keeps both, under different names:
   `selected` `#383838` and `text-selection` accent on black.
3. **`color.text`.** The terminal's zui theme sets it to silver `#b3b3b3`
   (`list_primary`) and the desktop's to `#f2f2f2` (`text`). The guide
   takes `#f2f2f2` as primary and `#b3b3b3` as secondary, as the cyber
   theme's tiers do.
4. **Corner radius.** Buttons, popups and cards use 3 px. Panel outlines
   come out at about 4 px (half of an 8.4 px cell), and numbered window
   tabs are square. The guide takes 3 px, with 4 px for panels. The
   Aura theme's cell tokens (`zui::kit::aura::theme`) set
   `radius.button` and `radius.card` to 0 cells, because a cell cannot
   be rounded.
5. **The gap between panels.** It is 18 px stacked and 16.8 px side by
   side, because a cell is not twice as tall as it is wide. The guide
   takes 18 px for both.
6. **Spacing in cells.** Columns are 8.4 px, so the guide rounds spacing
   to whole pixels on the web (8, 16, 32).
7. **Warning.** The cyber theme makes warning the accent, while the kit's
   default theme has an amber (`rgb(230, 180, 80)`). The guide takes the
   accent: Aura has no amber.
8. **`secondary` and `muted`.** In `ThemeColors` both are `#808080`. The
   guide's "secondary" is the list tier (`#b3b3b3`).
9. **White.** `cyber.rs` `WHITE` is the terminal's named white
   (`Color::White`). A terminal shows it in its own palette; the desktop
   draws `#ffffff`.
10. **The kit's default palette is not Aura's.** `zui/src/kit/theme.rs`
    `colors` (a blue accent `rgb(120, 170, 255)` on a blue-black
    `rgb(16, 16, 20)`) is a neutral fallback. Don't use it for Aura. The
    Aura theme, `zui::kit::aura` (`zui/src/kit/aura/`), carries the
    values of this guide, and both front ends now build on it.

Items 1 to 4 and 7 were where the terminal's and the desktop's zui
themes differed. Both now take their colours through the Aura theme's
one role table (`zui/src/kit/aura/palette.rs` `Palette::roles`), with
the values above; `zui/docs/design.md` section 10 records each choice.

The day palette (`themes/day.rs`: paper `#f7f7f7`, accent `#008573`)
exists for the user's choice. The website and this guide follow the night
look.
