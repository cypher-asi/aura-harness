---
name: Adopt IBM Carbon icons across the terminal UI and desktop
overview: 'Add one `Icon` module in `aura-ui` that holds IBM Carbon (Apache-2.0) outlines and today''s Unicode fallbacks. The desktop draws the outlines as vectors and the terminal keeps the Unicode glyphs. The work lands in three focused merge-queue changes: the module first, then the terminal swaps, then the desktop chrome swaps, with the chat panel''s icons left to the wgpu migration.'
created_at: 2026-12-02T19:39:01Z
author: 444f7d0ad0481515f7ef453a6f9d6d7f23044cdafa0234d0d84f0726d4fc015f
model: claude/claude-opus-5-5
machine: aura-rus234-444f
todos:
- id: coord
  content: Start the icon-module branch; message RUS232/RUS233 about the chat panel migration split
  status: pending
- id: gen
  content: Write gen_carbon_icons.mjs, generate icon/carbon.rs, add the Carbon LICENSE and NOTICE
  status: pending
- id: module
  content: 'Add the aura-ui icon module: Icon enum, fallbacks, codepoints, path parser and arcs, with tests'
  status: pending
- id: app-flag
  content: Add App::set_host_icons/icon in the terminal and turn it on in the desktop tab.rs
  status: pending
- id: desktop-draw
  content: Add desktop shapes/icon.rs (two-cell stamp, crisp nudge, icon_in) and its tests
  status: pending
- id: ship1
  content: Update the docs and changelog, run fmt/clippy/tests/file-size, ship change 1
  status: pending
- id: terminal-swaps
  content: 'Change 2: swap the non-chat terminal glyph sites to Icon, drop dead sketches, fix tests, ship'
  status: pending
- id: chrome-swaps
  content: 'Change 3: swap the desktop chrome quad glyphs to Carbon icons, delete glyphs.rs quads, ship'
  status: pending
- id: report
  content: Confirm all three changes are on main and report to COO2
  status: pending
---

# Adopt IBM Carbon icons across the terminal UI and desktop

Add one `Icon` module in `aura-ui` that holds IBM Carbon (Apache-2.0) outlines and today's Unicode fallbacks. The desktop draws the outlines as vectors and the terminal keeps the Unicode glyphs. The work lands in three focused merge-queue changes: the module first, then the terminal swaps, then the desktop chrome swaps, with the chat panel's icons left to the wgpu migration.

## Todos

- [ ] Start the icon-module branch; message RUS232/RUS233 about the chat panel migration split
- [ ] Write gen_carbon_icons.mjs, generate icon/carbon.rs, add the Carbon LICENSE and NOTICE
- [ ] Add the aura-ui icon module: Icon enum, fallbacks, codepoints, path parser and arcs, with tests
- [ ] Add App::set_host_icons/icon in the terminal and turn it on in the desktop tab.rs
- [ ] Add desktop shapes/icon.rs (two-cell stamp, crisp nudge, icon_in) and its tests
- [ ] Update the docs and changelog, run fmt/clippy/tests/file-size, ship change 1
- [ ] Change 2: swap the non-chat terminal glyph sites to Icon, drop dead sketches, fix tests, ship
- [ ] Change 3: swap the desktop chrome quad glyphs to Carbon icons, delete glyphs.rs quads, ship
- [ ] Confirm all three changes are on main and report to COO2

<!-- end of generated header: edit below -->

## What we have and what changes

`docs/icon-shortlist.md` recommends IBM Carbon (`@carbon/icons` 11.92.0, Apache-2.0), and nothing in it rules Carbon out. I checked the pinned package on jsDelivr. Every icon we need exists (`add`, `close`, `send`, `stop--filled`, `edit`, `copy`, `folder`, `folder--open`, `email`, `archive`, `tools`, `plug`, `screen`, `menu`, `maximize`, `minimize`, `cloud`, `home`, `attachment`, `document`, `image`, `settings`, `search`, `bot`). Each one is plain `<path d>` data on a 32 grid with nonzero fill, and some include SVG arcs. So we use **Carbon**, not Pixelarticons. We never use the `logo--*` icons.

Today the icons are hand-picked Unicode strings scattered through `aura-ui-terminal` renderers. The desktop also has its own quad glyphs in `surface/aura-desktop/src/chrome/glyphs.rs` (computer, wrench, plug, archive box, hamburger, expand corners) and tiny-skia sketches in `shapes/sketch.rs` (folders, cloud, `⤢` `⤡`).

## The icon module (change 1, lands first)

The module goes in `crates/ui/aura-ui/src/icon/`, not in `aura-ui-widgets` as the doc suggested. `aura-ui` is the crate that every front end and `aura-ui-widgets` already depend on, and its `host.rs` needs `☁` and `⌂` itself.

- `icon/mod.rs` defines `pub enum Icon` (Add, Close, Send, Stop, Edit, Copy, Folder, FolderOpen, Inbox, Archive, Tools, Plug, Computer, Menu, Maximize, Restore, Cloud, Home, Attach, File, Image, Settings, Search, Agent) and `Icon::ALL`. It also has `fallback()`, which returns today's glyph so the terminal and its tests don't change. `codepoint()` returns U+10F000 plus the index, which stays clear of the chevron range at U+10FE00 and the ring range at U+10FF00. `hosted()` returns that codepoint as a `&'static str`, padded with a space to the fallback's width, so layouts are identical in both modes. The module also has `from_char`, `carbon_name` and `path()`.
- `icon/carbon.rs` is generated and committed. For each icon it holds Carbon's raw path data as one `&'static str` on the 32 grid. That comes to about 7 KB for all of them, with no SVG files or fonts bundled.
- `icon/path.rs` parses SVG path data into absolute `Segment`s (move, line, cubic, close). It handles M L H V C S Q T A Z in both absolute and relative forms, with implicit repeats and compact numbers like `1.5.5`. `icon/arc.rs` converts arcs to cubics. No new dependency is needed.
- `repos/aura-harness/scripts/gen_carbon_icons.mjs` fetches the pinned SVGs and writes `carbon.rs`. It fails if an icon uses anything besides `<path>` (circle, rect, polygon, transform or fill-rule). It also copies the license.
- The license goes in `crates/ui/aura-ui/assets/carbon/LICENSE`, which is Apache-2.0 copied from the package. `NOTICE.md` next to it records the package, the version, the source URL, the icons used, and that we only took their path data (the §4(b) note of changes). This follows the OFL texts kept beside the desktop fonts.

The terminal `App` gets `set_host_icons(on)`, `host_icons()` and `icon(Icon) -> &'static str`. They are stored in `HostChrome` (`app/host_chrome.rs`), which is where the other `set_host_*` switches live. `surface/aura-desktop/src/tab.rs` turns this on next to `set_host_rings`. This is a per-App flag, not global state.

On the desktop, a new `shapes/icon.rs` handles icon characters. `shapes::draw` recognizes them first, and they are stamped two cells wide, as the folders and the cloud already are. The size is the largest even number of pixels that fits two cells, which is 16 px at the default font. The origin snaps to whole pixels, and each icon is filled with tiny-skia through `Outline` (it gains `cubic_to`). For each icon and size, the code tries a half-pixel nudge in x and y and keeps the one with the most fully covered pixels, then caches the result in the atlas. The doc measured this nudge as worth a few points of crispness. `shapes::icon_in(out, atlas, icon, rect, size, color)` centers an icon in any box, for the chrome.

## Terminal swaps (change 2)

Each non-chat site moves to `app.icon(Icon::…)`, or to `Icon::….fallback()` where there is no App:

- The `+` `StatusIcon`s in `renderer/agents/roster.rs`, `channels.rs`, `workflows.rs` and `agents/bench/mod.rs`.
- The project row's folders and its end `+` in `renderer/agents/projects.rs`.
- `PlacementView::mark` in `aura-ui/src/host.rs` gains a `hosted` argument, and its callers change with it.
- The header's `✕`, `⤢` and `⤡` (`renderer/header/`), and the `☰` in `app_header.rs`.
- The side tabs in `app/apps/agents_tab.rs` and `app/processes/side_tab.rs`.
- The bench panel's `×` and its `+` toggle, and the run log's `⧉`.
- `AGENT_ARCHIVE_GLYPH` in `aura-ui-widgets`.

After that, the desktop sketches that nothing emits any more (folders, cloud, `⤢` `⤡`) are removed from `shapes/sketch.rs` and `is_sketched`, after a grep confirms they are dead. Desktop tests that looked for the old glyphs are updated.

Some glyphs stay as they are, on purpose:

- The animated fold chevron, `›` and `‹`, status dots, rings, marks, spinners and box drawing. The doc says Carbon is too soft at 12 px inline.
- The repo rows' closed-PR `✕`, which is a status mark rather than a button.
- The window's own minimize, maximize and close controls.

## Desktop chrome swaps (change 3)

- `chrome/tabs/draw.rs` stamps Archive, Tools, Plug and Computer with `icon_in`.
- `tab_bar/quads.rs` stamps Menu for the hamburger and Add for the new-tab plus.
- `chrome/quads.rs` stamps Maximize and Restore in place of the corner brackets.
- The quad functions in `chrome/glyphs.rs` and their tests are deleted, and the file is removed if it ends up empty.

New tests check that each icon is centered in its box and lands inside it, as the old margin tests did.

## What the chat panel migration keeps

Another member is moving the chat panel to wgpu. To avoid colliding with that work, these files keep their glyphs, and the migration should take them from `Icon`:

- `renderer/input/` (send `→`, `■ Stop`, the attach `+`).
- `renderer/queue_panel/` (`⏎`, `✎`, `✕`, and the `+` / `—` toggle).
- `renderer/chat_lines/group.rs` (`✉`).
- `renderer/todo_drawer/` (`⤢` `⤡`).
- `aura-ui-widgets` `code_block` (`⧉`) and `image_preview`.

Before change 2, I message RUS232 and RUS233 to find the migration's owner, confirm this split (including the desktop chrome, which the chat header shares), and agree on who lands first if files overlap.

## Checks and shipping

For each change, I run `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop` and `bash scripts/check_file_size.sh` (500 lines at most per file). Each change gets a `changelog.d/<branch>.md`. I start each change with `git_start_task` and ship it with `git_ship`, then wait for main before starting the next. Change 1 also updates the status in `docs/icon-shortlist.md` to say Carbon was adopted and the license is recorded.

Tests in change 1:
- Every icon parses, and all its points stay within 0 to 32.
- Path parser table cases, plus arc endpoints.
- Codepoints round-trip and don't overlap the chevron or ring ranges.
- Each `hosted()` is as wide as its `fallback()` (checked in `aura-ui-terminal`, which already has `unicode-width`).
- On the desktop, every icon stamps a non-empty mask inside its two cells at 16, 24 and 32 px, and `Add`'s bars are fully covered at 16 px.

The terminal's opt-in "Aura Icons" font (step 4 of the doc) is left as a follow-up. A terminal can't load our vectors, so its default stays the Unicode fallbacks.
