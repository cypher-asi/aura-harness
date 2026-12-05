---
name: 'Right panel info: standard headers and rows'
overview: Paint the right column's info views (a channel's INFO, HOST, POLICIES and an empty QUEUE) at the standard list pitch, so their headings and lines are as tall as the standard collapsible header and single-line list row, instead of at the grid's own flat row height.
created_at: 2026-12-04T15:28:15Z
author: 0ea38ac308c69e69049358c23302e1d988014c1a2df2efe7b41647648f9b5808
model: claude/claude-opus-5-5
machine: aura-rus359-0ea3
todos:
- id: branch
  content: git_start_task for the right panel info rows task
  status: pending
- id: info-list
  content: 'channel_info.rs: Body::list instead of Body::new + document_band'
  status: pending
- id: doc-body
  content: 'chrome.rs: add Body::document, drop document_band from draw_doc; switch policies, host_tab, channel_queue draw_doc callers'
  status: pending
- id: flat-band
  content: 'list_bands.rs: rename document_band to flat_band (REPO strip only), reword docs; bands.rs doc comment'
  status: pending
- id: ui-tests
  content: 'list_padding.rs: empty QUEUE ONE_LINE, new INFO band test'
  status: pending
- id: desktop-tests
  content: panel_docs.rs band asserts for INFO/HOST/POLICIES; list_rows.rs INFO row height and icon column test
  status: pending
- id: docs
  content: STYLEGUIDE, design-system Decisions, changelog.d entry
  status: pending
- id: verify
  content: fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report queue entry id
  status: pending
---

# Right panel info: standard headers and rows

Paint the right column's info views (a channel's INFO, HOST, POLICIES and an empty QUEUE) at the standard list pitch, so their headings and lines are as tall as the standard collapsible header and single-line list row, instead of at the grid's own flat row height.

## Todos

- [ ] git_start_task for the right panel info rows task
- [ ] channel_info.rs: Body::list instead of Body::new + document_band
- [ ] chrome.rs: add Body::document, drop document_band from draw_doc; switch policies, host_tab, channel_queue draw_doc callers
- [ ] list_bands.rs: rename document_band to flat_band (REPO strip only), reword docs; bands.rs doc comment
- [ ] list_padding.rs: empty QUEUE ONE_LINE, new INFO band test
- [ ] panel_docs.rs band asserts for INFO/HOST/POLICIES; list_rows.rs INFO row height and icon column test
- [ ] STYLEGUIDE, design-system Decisions, changelog.d entry
- [ ] fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, check_file_size.sh
- [ ] git_ship and report queue entry id

<!-- end of generated header: edit below -->

## Why the info views look undersized

On the desktop every side-panel list asks for its rows through `App::list_rows` / `App::list_items`. That records a `ListBand` at the list pitch: a single-line row is `ListPitch::tall(1)` pixels (27 px at the 14 pt font), and headings are `ListBand::single` tall (q971). The info views opt out of this. A channel's INFO already draws the standard components (`ListHeading::foldable` headings, `ListItem` agent rows, `ListRow::Lines` details). But `render_channel_info` builds its body with `Body::new` and records a **flat band** through `app.document_band(...)`, which is one grid cell tall (18 px). The other right-column documents, HOST (side panel), POLICIES (Kernel panel) and QUEUE's no-target note, go through `Body::draw_doc`, which records the same flat band. So their section headers and fact/item lines are painted about two thirds the height of every other panel's rows. The custom sizing is that flat band.

The horizontal padding and type size already match. The document headings with `Info::list_headings` start at `pad_sides` plus `INDENT`, which is column 4, the same as `NAME_COLUMN`. They use `design::heading_text`. A stretched band row keeps the font size: `RowPitch::sized` changes only the cell height. Height is the only thing that differs.

## The change, in aura-ui-terminal

- In `renderer/channel_info.rs`, build the body with `Body::list(app, area, inner)` instead of `Body::new` and drop the `document_band` call and its "Flat, as a document's" comment. `draw_list` then records the heading rows (`shape_list_band` with `ListView::heading_lines`), the same way MEMBERS does. Scroll, heading hit areas and copy buttons already work from `body.rows()` and `body.visible()`, so they follow the cut rows.
- In `renderer/chrome.rs`, add `Body::document(app, panel, rows)`. It is a documented wrapper over `Body::list`: a document's lines are single-line list rows. Remove the `app.document_band(...)` call from `Body::draw_doc` and update its doc comment.
- Switch the three `draw_doc` callers to `Body::document`: `renderer/policies.rs` (`render_policies`), `renderer/host_tab/mod.rs` (`render_host`) and `renderer/channel_queue/mod.rs` (`draw_doc`). The queue change is one line, kept small because RUS351 is reworking that panel.
- In `app/list_bands.rs`, rename `document_band` to `flat_band`. Its only remaining user is the REPO filter strip (`renderer/repo_tab/strip.rs`), which is a row of chips, not headers or items, so it stays at the grid's height. Reword the module and `ListBand` docs that say a document is a flat band.

A terminal is unchanged: at the default pitch `list_rows` returns its rows untouched and records nothing.

Shared components are used as they are. `ListHeading`, `ListItem`, `Info` and the desktop fold code are not modified, so this doesn't collide with RUS353's expand/collapse animation.

## Desktop side

`aura-desktop` needs no code change. A non-flat band is painted by `paint_band_piece` from the view (`PanelList`), the way MEMBERS and CHANNELS are. Only doc comments change: `paint/bands.rs` says the flat band is a document's, so it will name the REPO strip instead.

## Tests

- `renderer/tests/list_padding.rs`: the empty-QUEUE assertion now expects `ONE_LINE` instead of `DESKTOP.cell`, and the module doc is updated. A new test checks that a channel's INFO at `DESKTOP` pitch is a band of `ONE_LINE` rows, `single == tall`, with its headings recorded in `heads`.
- `shell/snapshot/panel_docs.rs`: the INFO test's `"flat"` assertion becomes "a single-line list row": `band.tall == band.single` and `band.tall` greater than the cell height. The HOST and POLICIES tests gain the same assertion on their band. `same_both_ways` keeps checking they paint from their views.
- `shell/snapshot/list_rows.rs`: a new test opens a channel's INFO next to CHANNELS. It checks that INFO's band rows have CHANNELS' nominal row height exactly, and that its painted row heights (via `paint::band_row_span`) are within a few pixels of a CHANNELS row and well above a grid cell. It also checks on the window's pixels that INFO's chevrons and agent dot are centred in the icon column (`assert_lined_up`), and runs `same_both_ways`.

## Docs and changelog

- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: the paragraph on hosted info documents (around line 1570) will say the desktop paints a document's lines as single-line list rows at the list pitch rather than "at the grid's own row height".
- `docs/design-system.md` Decisions: add one bullet stating that side-panel info documents and a channel's INFO use the single-line list row height on the desktop.
- `repos/aura-harness/changelog.d/<branch>.md`: a new "Changed" entry.

## Decisions

- **Wrapped prose gets the list pitch.** Wrapped prose in a document (a long description, PROJECT's note) gets a list row per line. That looks airier than before, but every line in the right column then sits on the same pitch as the lists. The alternative was to stretch only headings and keep prose flat, which mixes two pitches in one panel.
- **The REPO filter strip stays flat.** It is a strip of chips, not headers or item lines.
- **Views outside the side panels are out of scope.** The PROCESS and RECORD views and a queue entry's detail open over the chat, and the MEMORY history view isn't hosted by the desktop.

## Verification

Run from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then `git_ship`, and report the queue entry id.
