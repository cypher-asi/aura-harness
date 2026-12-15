# Icon library shortlist

Status: **adopted, IBM Carbon** (`@carbon/icons` 11.92.0, Apache-2.0).
The license and a note of what we took are in
`ui/aura-ui/assets/carbon/` (`LICENSE`, `NOTICE.md`). The rest of this
doc is the proposal the set was picked from; "Using the icons" below
says how the UI draws them now.

## Using the icons

- **One module.** `aura_ui::icon::Icon` (re-exported as
  `aura_ui_terminal::Icon`) names every icon: `Add`, `Close`, `Send`,
  `Stop`, `Edit`, `Copy`, `Folder`, `FolderOpen`, `Inbox`, `Archive`,
  `Tools`, `Plug`, `Computer`, `Menu`, `Maximize`, `Restore`, `Cloud`,
  `Home`, `Attach`, `File`, `Image`, `Settings`, `Search`, `Agent`, `Key`,
  `Power`, `User`, `Subtract`, `FoldClosed`, `FoldOpen`, `Submenu` and
  `Laptop`.
  UI code names an icon, never a character. A new icon is appended to
  `Icon::ALL`, so the codepoints already handed out never move.
- **In the terminal UI**, write `app.icon(Icon::Send)`. A terminal gets
  `Icon::fallback()`, the Unicode glyph we drew before. The desktop
  turns on `App::set_host_icons`, so it gets `Icon::hosted()`: a
  private-use character from U+10F000, padded to the fallback's width,
  so the layout is the same either way. Code without an `App` uses
  `Icon::glyph(hosted)`; a list view's rows take it from
  `ListView::with_icons`. A terminal whose font has Carbon at those
  codepoints can opt in with the appearance's `icon_font` (Settings ›
  Appearance), off by default.
- **On the desktop**, `shapes::draw` fills a hosted icon from Carbon's
  outline across its cell and the next, which must be blank, at the
  largest even size that fits (16 px at the default font), nudged half a
  pixel where that makes its lines sharper. Chrome that draws in pixels
  calls `shapes::icon::icon_in(out, atlas, icon, rect, size, color)`.
- **The outlines** are Carbon's path data, about 5.5 KB of strings in
  `ui/aura-ui/src/icon/carbon.rs`, parsed by `icon/path.rs` (no SVG
  files, fonts or new dependencies). To add an icon, add it to
  `scripts/gen_carbon_icons.mjs`, run
  `node repos/aura-harness/scripts/gen_carbon_icons.mjs`, then add the
  variant and list it in `NOTICE.md`.

**"local" is the laptop.** The footer's placement switch marks an agent
that runs on this machine with `Icon::Laptop`, Carbon's `laptop` (`💻`
in a terminal, two columns as the cloud's mark is). It used to share
`home` with the dock's Home app, which read as "go home" rather than
"here". `screen` (`Icon::Computer`) was the other candidate, but it is
already HOST's tab, so a second meaning would blur both. Carbon's
`laptop.svg` carries a `translate(0 .005)`, which the generator drops as
it moves nothing at 16 px; any larger transform still stops it.

Status dots and rings, marks, spinners and box drawing keep their
glyphs: they are drawn per cell already, and Carbon is too soft at 12 px
inline. The fold chevron of the shared list heading and the menu's
submenu mark are Carbon's (`chevron--right`, `chevron--down`); the other
fold arrows (an agent's, the chat's steps) keep the sketched chevron. A
Carbon chevron turning on a click is drawn from U+10FD00 on, the
sketched one from U+10FE00.

The goal is to replace the hand-picked Unicode glyphs we use as icons
today (`▸` chevrons, `+` buttons, dots and arrows) with one real
outline icon set. The set should look futuristic and unusual, and it
should match the minimal UI. That rules out the sets everyone uses:
Lucide/Feather, Heroicons, Material, Font Awesome, Tabler and Phosphor.

Paths are relative to `repos/aura-harness/crates/`. `desktop/` is
`surface/aura-desktop/src/` and `terminal/` is `ui/aura-ui-terminal/src/`.

## The short answer

Four sets made the shortlist: **IBM Carbon**, **Pixelarticons**,
**Iconoir** and **Teenyicons**. The pick is **IBM Carbon**. It has an
engineered, square-ended line that reads futuristic rather than
friendly, it has every icon we need (a real stop, a send and an agent
icon included), and it is actively maintained under Apache-2.0.
**Pixelarticons** is the bold alternative: pixel lines that look at home
on our cell grid and are the crispest set at 12 and 24 px, but softer at
16 px.

## Preview

The same fourteen icons from each set, on the cyber theme's `#191919`
background. Icons are silver (`#b3b3b3`) and the status dot is the
accent (`#01f4cb`). Each set is shown at 12 px (inline beside 14 px
text), 16 px (buttons, two cells wide) and 24 px (title-bar boxes),
then in a list row and the chat input. The first band shows the glyphs
we draw today, with `—` where nothing is drawn.

<img src="icons/shortlist@2x.png" width="942" alt="The fourteen icons from today's glyphs, IBM Carbon, Pixelarticons, Iconoir and Teenyicons at 12, 16 and 24 px on the dark theme, each with a list row and a chat input row">

[`icons/shortlist.png`](icons/shortlist.png) is the same sheet pixel for
pixel at 1x, as a screen without HiDPI shows it.
[`icons/shortlist@2x.png`](icons/shortlist@2x.png) is the HiDPI version
shown above.

## 1. How icons are drawn today

Both front ends draw from the same ratatui cell buffer, so every icon
starts as a character in a cell.

- **Terminal UI** (`terminal/`, `ui/aura-ui-widgets/src/`): icons are
  Unicode characters in string constants, drawn by whatever font the
  user's terminal has. Coverage and look vary from terminal to terminal.
- **Desktop** (`desktop/`): it paints the same cells with cosmic-text.
  It bundles Geist Mono and Inter (`desktop/theme.rs`, through
  `include_bytes!`). A cell is 0.6 em by 1.3 em, which is 8.4 by 18.2 px
  at the default 14 px font. `shapes::draw` (`desktop/shapes/mod.rs`)
  intercepts known characters before the font sees them. Box drawing
  and blocks become quads, and a list in `is_sketched` is stroked with
  tiny-skia into the glyph atlas (`desktop/shapes/sketch.rs`). That list
  covers the fold chevron (with a private-use range from U+10FE00 for
  the turning animation), the folders, the cloud, checks, triangles,
  dots, rings and squares. The title bars draw their own icons as quads
  in `desktop/chrome/glyphs.rs`: the computer, the wrench, the plug, the
  archive box, the hamburger and the expand corners.

### Every glyph used as an icon

| Role | Glyph today | Main places |
|---|---|---|
| Fold chevron | `▸` `▾` (the desktop sketches them and animates the turn) | `terminal/view.rs`, `view/mail.rs`, `renderer/channel_side.rs`, `renderer/flow_timeline.rs`, `renderer/sandbox.rs`, `renderer/graph.rs`, the activity groups |
| Step and menu chevron | `›` `‹` | `renderer/context_menu.rs`, `renderer/repo_tab/strip.rs`, the benchmark forms, `renderer/modals/channel_form.rs` |
| Plus, add | `+` | `StatusIcon::new("+")` in `renderer/agents/roster.rs`, `channels.rs`, `workflows.rs` and `agents/bench/mod.rs`; a project row's ` + ` (`app/mod.rs`); the queue and bench collapse toggles |
| Close, remove | `✕` `×` | `renderer/queue_panel/mod.rs`, `renderer/header/draw.rs`, `renderer/repo_tab/rows.rs`, `aura-ui-widgets` `components/agent_row.rs` and `image_preview` |
| Send | `→` (the chat prompt), `⏎` (Send Now) | `renderer/input/mod.rs`, `renderer/queue_panel/mod.rs` |
| Stop | `■ Stop` | `renderer/input/mod.rs` |
| Edit | `✎` | `renderer/queue_panel/mod.rs` |
| Folder | `🗀` `🗁` (the desktop sketches them) | `renderer/agents/projects.rs` |
| Inbox, mail | `✉` | the aura-app inbox hooks (the chat's inbox row leads with the fold chevron instead) |
| Side tabs | `📦` `🔧` `🔌` `🖥` in the terminal; quads on the desktop | `app/apps/agents_tab.rs`, `app/processes/side_tab.rs`, `desktop/chrome/glyphs.rs` |
| Menu | `☰` (the desktop draws a quad hamburger) | `renderer/app_header.rs`, `desktop/tab_bar/quads.rs` |
| Expand, restore | `⤢` `⤡` | `renderer/header/mod.rs`, `renderer/todo_drawer/mod.rs` |
| Copy | `⧉` | `aura-ui-widgets` `components/code_block/mod.rs`, `renderer/run_log/mod.rs` |
| Status dots and rings | `●` `○` `◐` `◑` `◒` `◓` `◔` `◕` `◌` `◦` | `renderer/app_header.rs`, `components/status_dot.rs`, `components/status.rs`, `app/hud/context_usage.rs`, `renderer/host_tab.rs`, `animation/spinner.rs` |
| Marks | `✓` `✗` `⊘` `☐` `☒` `▣` `◆` `◇` `⬢` `⏱` | plans, tasks, policies, members, tool cards, the flow timeline |
| Places | `☁` `⌂` | `ui/aura-ui/src/host.rs` |
| Arrows | `→` `←` `↑` `↓` `↩` `↳` `↪` `↻` `↕` `↔` `⇧` | menus, help, flow cards, repo rows |

Attach, file, image, settings, search and agent/bot have no icon
today. The upload work under way (the input's `+` button and attachment
chips, see `desktop-native-chat.md`) needs attach, file and image first.

Not every glyph should become an icon. Progress rings, spinners, braille
and box drawing are drawn exactly per cell already and stay as they
are. The set replaces the pictograms: chevrons, plus, close, send, stop,
edit, copy, folder, inbox, the side tabs, menu, expand and the new
attachment icons.

## 2. What each front end can take

### Desktop: vectors in the atlas

The desktop already has everything a vector set needs. The path in is:

1. A semantic `Icon` enum in `aura-ui-widgets` (`Icon::Send`,
   `Icon::Attach` and so on), so the UI code names an icon rather than a
   character.
2. Each variant maps to a private-use codepoint from U+10F000, clear of
   the chevron range at U+10FE00. The terminal renderer writes that
   character into the cell.
3. `shapes::draw` on the desktop sees the codepoint and stamps the
   icon's outline through the existing `stamp_char` atlas path. The
   atlas already keys shapes by codepoint, cell size and sub-pixel
   phase, so every zoom level and DPI gets its own raster.
4. Icons take two cells, as the folders and the cloud already do. Two
   cells are 16.8 px wide at the default 14 px font, which holds a 16 px
   icon.

The SVG path data would be turned into Rust at build time by a small
generator that writes a committed table of path commands (move, line,
cubic, close) per icon. tiny-skia's `PathBuilder` draws that directly,
so no SVG parser such as `usvg` is needed at runtime. Pixelarticons
could go further: it is only axis-aligned squares, so its icons could
be drawn as quads the way `desktop/chrome/glyphs.rs` draws the title-bar
icons today.

The alternative is an icon font: generate a TTF from the SVGs (for
example with fantasticon) and register it with the bundled fonts in
`theme.rs`. It is less code, but font hinting decides the pixels, the
stroke weight can't be tuned per size, and the per-size snapping the
atlas does is lost. Vectors in the atlas are the recommended path.

### Terminal: plain Unicode by default, a font as an opt-in

A terminal can't load our fonts, and we can't detect which glyphs the
user's font has. So the terminal keeps plain Unicode as the default
(today's glyphs, mapped from the same `Icon` enum) and gets an opt-in
setting:

- **`unicode`** (default): today's glyphs, which work everywhere.
- **`font`**: the same private-use codepoints the desktop uses, for
  users who install the generated "Aura Icons" TTF (or a Geist Mono
  patched with it, the way Nerd Fonts patches fonts). Icon fonts draw
  past their cell, so an icon is always followed by a space.

Nerd Font codepoints alone are not an option for the set itself: the
sets Nerd Fonts carries are the common ones the user ruled out (Font
Awesome, Material Design, Codicons, Octicons). A `nerd` mapping could
still be added later for people who already run a Nerd Font.

## 3. The shortlist

All four were checked against their npm packages and jsDelivr listings
on 2 December 2026. Counts are the outline icons in the folder we would
use.

| | IBM Carbon | Pixelarticons | Iconoir | Teenyicons |
|---|---|---|---|---|
| Package | `@carbon/icons` 11.92.0 | `pixelarticons` 2.4.2 | `iconoir` 7.12.2 | `teenyicons` 0.4.1 |
| License | Apache-2.0 | MIT | MIT | MIT |
| Icons | about 2,640 | about 1,036 (with `-sharp` variants) | about 1,380 | about 600 outline |
| Grid and line | 32 grid, 2-unit line (1 px at 16 px), square ends, drawn as filled outlines | 24 grid, 2 px square pixels, axis-aligned only | 24 grid, 1.5 stroke, round caps and joins | 15 grid, 1-unit line, square caps |
| Look | engineered, technical, precise | pixel art, terminal and retro-futurist | refined, soft, friendly | hairline, tiny, plain |
| Maintenance | IBM's design system, 419 releases, latest November 2026 | one maintainer, steady releases, latest October 2026 | active, 52 releases, latest November 2026 | frozen since February 2021; we would vendor it |
| Our 14 icons | all: `chevron--right` `add` `close` `send` `stop` `attachment` `document` `image` `folder` `settings` `search` `email` (no inbox tray) `bot` / `ai-agent` `circle--filled` | all: `chevron-right` `plus` `close` `send` `stop` `attachment` `file` `image` `folder` `settings-cog` `search` `inbox` `robot` `circle` | 11: no stop (`square` stands in), no inbox (`mail-in`), no bot (`cpu`); `nav-arrow-right` `plus` `xmark` `send` `attachment` `page` `media-image` `folder` `settings` `search` `circle` | all: `right` `add` `x` `send` `stop` `attach` `file` `image` `folder` `cog` `search` `inbox` `robot` `circle` |
| Desktop fit | outlines fill directly with tiny-skia, no stroke settings to match | could be pure quads, like the title-bar icons | strokes need width and caps per size | strokes need width per size; native at 15 and 30 px only |
| Terminal font fit | good: solid outlines make clean font glyphs | good, best at a cell height that is a multiple of 12 | fine, strokes become outlines in the generator | thin at terminal sizes |

### How crisp each set is

A line icon looks sharp when its lines land on whole pixels and soft
when they straddle two. The numbers below are the share of each set's
inked pixels that are fully on, over all fourteen icons, rasterized with
tiny-skia through resvg as the desktop would. Curves and diagonals are
never fully on, so no set reaches 100% except a pixel set at its own
grid. The number in brackets is the same with each icon nudged by the
half pixel that suits it best, which the desktop's per-icon placement
could do.

| Set | 12 px | 16 px | 24 px | 32 px (16 px on HiDPI) |
|---|---|---|---|---|
| IBM Carbon | 4% (6%) | 36% (39%) | 36% (39%) | 62% (65%) |
| Pixelarticons | 47% (86%) | 19% (27%) | 100% (100%) | 50% (50%) |
| Iconoir | 0% (0%) | 2% (15%) | 12% (30%) | 42% (44%) |
| Teenyicons | 0% (0%) | 20% (23%) | 29% (35%) | 42% (49%) |

What this means for us:

- **Carbon** is the sharpest vector set at 16 px and clearly the
  sharpest on HiDPI screens (32 px). At 12 px its 2-unit line becomes
  three quarters of a pixel and goes grey, so it should not be used
  inline at 12 px.
- **Pixelarticons** is pixel-perfect at 24 px and nearly so at 12 px,
  the two sizes that halve its grid. At 16 px each of its pixels covers
  one and a third screen pixels and blurs; it wants 12 or 24 px slots,
  not 16.
- **Iconoir** and **Teenyicons** are soft at our small sizes. Iconoir's
  round, thin strokes look smooth rather than blurry, but they lose
  contrast at 12 and 16 px on a dark background.

### Considered and dropped

- **IconPark** (ByteDance, Apache-2.0): friendly and rounded by
  default, and its packages have had no release since 2022.
- **Solar**, **MingCute** and **Hugeicons**: good sets, but soft and
  rounded, the opposite of the technical look asked for. Hugeicons'
  free tier is a small part of a paid set.
- **System UIcons**: about 430 icons on a 21 grid, too small a set.
- **HackerNoon Pixel Icon Library**: a pixel set like Pixelarticons, but
  with about 250 regular icons and no send, stop or plain file icon.

## 4. Recommendation

**IBM Carbon.** It is the closest match to what was asked for:

- **Futuristic and unusual.** Its square-ended, evenly weighted line
  looks engineered rather than friendly. It is common inside IBM's own
  products but rarely seen elsewhere, and nowhere near as familiar as
  Lucide or Material.
- **It covers everything.** It is the only vector set with all fourteen
  icons, including a real stop, a send, and two agent icons (`bot` and
  `ai-agent`). With about 2,640 icons it also covers what we will need
  later (copy, edit, expand, archive, plug, terminal).
- **It is the sharpest vector set at our sizes**, at 16 px and on HiDPI.
  Inline spots at 12 px keep today's sketched chevrons and dots, which
  are drawn per cell size already.
- **It is easy to draw.** Its icons are filled outlines, so tiny-skia
  fills them with no stroke settings to tune, and they make clean font
  glyphs for the terminal's opt-in font.
- **It is maintained and safe to bundle.** IBM releases it every few
  weeks. Apache-2.0 allows bundling as long as we ship its license text.
  We would not use the `logo--*` icons, which show other companies'
  trademarks.

**Pixelarticons** is the choice if the user wants a bolder look that is
clearly ours. Its pixel lines echo the cell grid, the braille spinners
and the block glyphs, and it is the crispest set at 12 and 24 px. The
cost is that it wants 12 or 24 px slots instead of 16, and it reads more
retro than sleek. **Iconoir** is the refined, softer option and is
missing three of our icons. **Teenyicons** is frozen and too thin at our
sizes.

### What the rollout would do

The rollout is a follow-up task and not part of this doc's change. In
order:

1. Vendor the chosen icons (only the ones we use) with their license
   under `desktop/assets/icons/`, and a generator that turns them into a
   Rust path table.
2. Add the `Icon` enum and its Unicode fallbacks in `aura-ui-widgets`,
   and move the pictogram constants listed in section 1 onto it, one
   area at a time, coordinating with whoever owns that area.
3. Draw the private-use codepoints in `shapes::draw` on the desktop, two
   cells wide, and replace the quad icons in `desktop/chrome/glyphs.rs`.
4. Generate the "Aura Icons" font and add the terminal's `font` icon
   setting.

## Regenerating the preview

The preview comes from [`icons/preview.mjs`](icons/preview.mjs). It
fetches the SVGs at pinned versions, lays out the sheet, renders it with
resvg (the same tiny-skia rasterizer the desktop uses, with the bundled
Geist Mono and Inter) and prints the crispness table above.

```sh
cd "$(mktemp -d)" && npm i @resvg/resvg-js
node /path/to/repos/aura-harness/docs/icons/preview.mjs
```

## Credits and licenses

The preview images show icons from these sets, used under their
licenses:

- IBM Carbon icons, Copyright IBM Corp., Apache License 2.0,
  <https://github.com/carbon-design-system/carbon>.
- Pixelarticons, Copyright (c) 2019 Gerrit Halfmann, MIT License,
  <https://github.com/halfmage/pixelarticons>.
- Iconoir, Copyright (c) 2021 Luca Burgio, MIT License,
  <https://github.com/iconoir-icons/iconoir>.
- Teenyicons, Copyright (c) 2020 Anja van Staden, MIT License,
  <https://github.com/teenyicons/teenyicons>.
