---
name: Icon library shortlist and preview
overview: Write a docs-only page under repos/aura-harness/docs that lists every glyph used as an icon today, explains how each front end could take a real icon set, and compares four distinctive outline sets in a rendered preview on our dark theme, ending with a recommendation. No UI code changes.
created_at: 2026-12-02T07:10:43Z
author: 96bcac7084e2e9e092f8e3cc86607b1321a9233e36a5181636fbc3ff4f24dfb2
model: claude/claude-opus-5-5
machine: aura-rus229-96bc
todos:
- id: script
  content: 'Write docs/icons/preview.mjs: fetch pinned SVGs, compose the sheet SVG, render 1x and 2x PNG with resvg-js, print crispness'
  status: pending
- id: render
  content: Run the script in a scratch dir, check PNG sizes and crispness numbers, adjust layout if anything clips
  status: pending
- id: doc
  content: 'Write docs/icon-shortlist.md: inventory, front-end options, candidate table, images, crispness, recommendation, credits'
  status: pending
- id: changelog
  content: Add changelog.d/icon-library-shortlist-unique-outline-se-rus229.md (docs only)
  status: pending
- id: ship
  content: git_ship and confirm the merge to main
  status: pending
- id: report
  content: Report the shortlist and pick to COO2 in a few sentences
  status: pending
---

# Icon library shortlist and preview

Write a docs-only page under repos/aura-harness/docs that lists every glyph used as an icon today, explains how each front end could take a real icon set, and compares four distinctive outline sets in a rendered preview on our dark theme, ending with a recommendation. No UI code changes.

## Todos

- [ ] Write docs/icons/preview.mjs: fetch pinned SVGs, compose the sheet SVG, render 1x and 2x PNG with resvg-js, print crispness
- [ ] Run the script in a scratch dir, check PNG sizes and crispness numbers, adjust layout if anything clips
- [ ] Write docs/icon-shortlist.md: inventory, front-end options, candidate table, images, crispness, recommendation, credits
- [ ] Add changelog.d/icon-library-shortlist-unique-outline-se-rus229.md (docs only)
- [ ] git_ship and confirm the merge to main
- [ ] Report the shortlist and pick to COO2 in a few sentences

<!-- end of generated header: edit below -->

## Context

The user wants to replace our ad-hoc Unicode glyphs with a real, distinctive outline icon set. This task only researches and presents a shortlist. It lands as a doc plus preview images through the merge queue. Other members are editing the chat input, the inbox chevrons and the sidebar, so nothing outside `docs/` and `changelog.d/` changes. Docs-only entries skip the harness checks in `.aura/queue-check.sh` (its `NO_CRATE` pattern), so the queue only needs to merge.

## How icons are drawn today (already researched)

There are two front ends. Both draw from the same ratatui cell buffer.

- **Terminal UI** (`crates/ui/aura-ui-terminal`, `aura-ui-widgets`): icons are Unicode characters in string constants, drawn by whatever font the user's terminal has.
- **Desktop** (`crates/surface/aura-desktop`): it paints the same cells with cosmic-text. The fonts are bundled Geist Mono and Inter (`theme.rs`, `include_bytes!`), and a cell is 0.6 em by 1.3 em, so 8.4 by 18.2 px at the default 14 px. `shapes::draw` (`shapes/mod.rs`) intercepts known characters. Box drawing becomes quads. A whitelist in `is_sketched` is stroked with tiny-skia into the glyph atlas (`shapes/sketch.rs`), including a private-use range at U+10FE00 for animated chevrons. The title bars draw their own icons as quads in `chrome/glyphs.rs`: computer, wrench, plug, archive box, hamburger and expand corners.

The glyphs that work as icons, and where they appear (the doc's inventory table):

| Role | Glyph today | Main places |
|---|---|---|
| Fold chevron | `▸` `▾` (desktop sketches them, animates via U+10FE00..) | `view.rs`, `view/mail.rs`, `channel_side.rs`, `flow_timeline.rs`, `sandbox.rs`, `graph.rs`, activity groups |
| Step / menu chevron | `›` `‹` | `context_menu.rs`, `repo_tab/strip.rs`, benchmarks forms, `channel_form.rs` |
| Plus / add | `+` | `StatusIcon::new("+")` in `agents/roster.rs`, `channels.rs`, `workflows.rs`, `agents/bench/mod.rs`; project row `" + "` (`app/mod.rs`); queue and bench collapse toggles |
| Close / remove | `✕` `×` | `queue_panel/mod.rs`, `header/draw.rs`, `repo_tab/rows.rs`, `agent_row.rs`, `image_preview` |
| Send | `→` chat prompt, `⏎` Send Now | `renderer/input/mod.rs`, `queue_panel/mod.rs` |
| Stop | `■ Stop` | `renderer/input/mod.rs` |
| Edit | `✎` | `queue_panel/mod.rs` |
| Folder | `🗀` `🗁` (desktop sketches them) | `agents/projects.rs` |
| Inbox / mail | `✉` | `chat_lines/group.rs`, aura-app inbox hooks |
| Tabs | `📦` `🔧` `🔌` `🖥` (terminal); quads on the desktop | `agents_tab.rs`, `processes/side_tab.rs`, `chrome/glyphs.rs` |
| Menu | `☰` (desktop draws a quad hamburger) | `app_header.rs`, `tab_bar/quads.rs` |
| Expand / restore | `⤢` `⤡` | `header/mod.rs`, `todo_drawer/mod.rs` |
| Copy | `⧉` | `code_block/mod.rs`, `run_log/mod.rs` |
| Status dots and rings | `●` `○` `◐` `◑` `◒` `◓` `◔` `◕` `◌` `◦` | `app_header.rs`, `status_dot.rs`, `status.rs`, `hud/context_usage.rs`, `host_tab.rs`, `spinner.rs` |
| Marks | `✓` `✗` `⊘` `☐` `☒` `▣` `◆` `◇` `⬢` `⏱` | plans, tasks, policies, members, tool cards, timeline |
| Places | `☁` `⌂` | `aura-ui/src/host.rs` |
| Arrows | `→` `←` `↑` `↓` `↩` `↳` `↪` `↻` `↕` `↔` `⇧` | menus, help, flow cards, repo rows |

Attach, file, image, settings, search and agent/bot have **no icon today**.

## What each front end can take (doc section)

- **Desktop:** the recommended path is vectors in the atlas, with no icon font. A follow-up adds a semantic `Icon` enum whose variants map to private-use codepoints (for example U+10F000.., clear of the chevron range). `shapes::draw` stamps the set's path data through the existing `stamp_char` atlas path, keyed by codepoint, cell size and sub-pixel phase. Icons are two cells wide, as the folder and cloud already are: 2 × 8.4 px holds a 16 px icon at 14 px font. This keeps per-size snapping and works at every zoom and DPI. The alternative is a generated TTF (for example with fantasticon) registered with the bundled fonts. It is simpler, but it loses snapping and weight control.
- **Terminal:** a terminal can't load our fonts, and we can't detect what the user's font covers. So add an opt-in mode with plain Unicode as the default (today's glyphs). In `font` mode we emit the same private-use codepoints, for users who install the generated "Aura Icons" TTF or a Geist Mono patched with it, the way Nerd Fonts patches fonts. Always emit icon + space, because icon fonts overflow into the next cell. Nerd Font codepoints alone would mean the common sets the user ruled out (Codicons, Material, Font Awesome). They could still be an extra `nerd` mapping for people who already have a Nerd Font.

## The four candidates

All four were checked against npm and jsDelivr listings:

| Set | License | Size | Stroke | Maintenance | Our 14 icons |
|---|---|---|---|---|---|
| IBM Carbon (`@carbon/icons` 11.92) | Apache-2.0 | ~2,640 (32 grid) | outlined shapes, 2 units on 32, so 1 px at 16 px, square terminals | IBM, 419 releases, latest Nov 2026 | all: `chevron--right` `add` `close` `send` `stop` `attachment` `document` `image` `folder` `settings` `search` `email` (no inbox) `bot`/`ai-agent` `circle--filled` |
| Iconoir 7.12 | MIT | ~1,380 regular | 1.5 px stroke on 24, round caps and joins | active, 52 releases | `nav-arrow-right` `plus` `xmark` `send` `square` (no stop) `attachment` `page` `media-image` `folder` `settings` `search` `mail-in` (no inbox) `cpu` (no bot) `circle` |
| Pixelarticons 2.4 | MIT | ~1,036 (with `-sharp` variants) | 2 px pixel strokes on a 24 grid, axis-aligned only | active, release Oct 2026 | all: `chevron-right` `plus` `close` `send` `stop` `attachment` `file` `image` `folder` `settings-cog` `search` `inbox` `robot` `circle` |
| Teenyicons 0.4 (outline) | MIT | ~600 outline | 1 px on a 15 grid, square caps | frozen since 2021 (we would vendor it) | all: `right-small` `add` `x` `send` `stop` `attach` `file` `image` `folder` `cog` `search` `inbox` `robot` `circle` |

The doc also gives one line each on sets considered and dropped: IconPark (dormant, friendly by default), Hugeicons, Solar and MingCute (soft and rounded), System UIcons (too small), and the HackerNoon pixel set (248 icons, gaps).

## The preview

The preview is made with a small Node script, `docs/icons/preview.mjs`. It stays under `docs/` so the entry remains docs-only. It runs in a scratch dir with `npm i @resvg/resvg-js`. resvg rasterizes with tiny-skia, the same rasterizer as the desktop, so the pixels are what we would ship. The script:

- Fetches the 14 SVGs per set at pinned versions from jsDelivr. Icon order: chevron, plus, close, send, stop, attach, file, image, folder, settings, search, inbox, agent/bot, status dot.
- Builds one sheet SVG on `#191919`, the cyber background. Icons are silver `#b3b3b3` and the status dot is accent `#01f4cb`. Labels use the bundled Geist Mono and Inter loaded through resvg's `fontFiles`.
- Draws one band per set. A band has a row each at 12 px (inline beside 14 px text), 16 px (buttons; fits two cells) and 24 px (title-bar boxes and 12 px at 2x). It then adds an in-context strip: a list row (`chevron bot RUS229 rust-engineer ● `) and an input row (`+ attach  Ask anything … send`) in Geist Mono at 14 px.
- Draws a first band showing today's glyphs, set in Geist Mono with DejaVu Sans fallback, with `—` where there is no icon today.
- Places icons on whole pixels and writes `docs/icons/shortlist.png` at 1x (pixel for pixel) and `shortlist@2x.png` (HiDPI).
- Prints a crispness number per set and size: the share of inked pixels that are fully on. The doc quotes it, since sharpness at 12 and 16 px is the main technical difference. Pixelarticons is expected to blur at 12 and 16 px because it is only crisp at multiples of 24.

## Recommendation (provisional, confirmed by the crispness numbers)

**IBM Carbon.** Its square-ended, engineered line reads futuristic rather than friendly. It is common inside IBM's products but rare elsewhere. It is the only set that covers every icon we need, including `ai-agent` and `bot`, plus a stop and a real send. It is drawn on a 32 grid with 2-unit lines, so it is pixel-exact at 16 and 32 px, our button size and its 2x. It is filled outlines, so tiny-skia fills it with no stroke tuning. It is actively maintained, and Apache-2.0 allows bundling as long as we ship its LICENSE.

**Pixelarticons** is the bold alternative, if the user wants overt terminal character. Its axis-aligned pixels map straight onto desktop quads. The cost: it is crisp only at 24 and 48 px, unless the desktop snaps each rectangle. **Iconoir** is the refined, softer option. **Teenyicons** is the hairline option for tiny sizes, but it is frozen.

If the crispness numbers show Carbon muddy at 12 px, the doc says so and still picks it for 16 px and up, with today's sketched chevrons and dots kept for the inline 12 px spots.

## Landing

The build adds `repos/aura-harness/docs/icon-shortlist.md` (inventory, front-end options, comparison table, both images, recommendation, credits and licenses). It also adds `docs/icons/` (the script and two PNGs, kept under about 400 KB) and `repos/aura-harness/changelog.d/icon-library-shortlist-unique-outline-se-rus229.md` (`##### Added`, docs only). The build reuses the current branch `aura/icon-library-shortlist-unique-outline-se-rus229` and ships with `git_ship`. It doesn't wait on PR checks; it waits for the queue to report the merge, then reports the shortlist and pick to COO2.
