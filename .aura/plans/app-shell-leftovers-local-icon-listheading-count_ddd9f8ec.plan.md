---
name: 'App shell leftovers: local icon, ListHeading count, dead title-bar icon code'
overview: Give the footer's "local" its own Carbon laptop icon, move the left panel's ad hoc section count into the shared ListHeading and use it on the headings that fold away a list, and delete the title-bar icon-tab layout that only the old agents tab bar fed.
created_at: 2026-12-02T23:24:16Z
author: 540b157262d5817c388feb8d72dc29d578e0afe03c0faee9d1c408cd594c14c8
model: claude/claude-opus-5-5
machine: aura-rus251-540b
todos:
- id: laptop-icon
  content: Vendor Carbon laptop (generator accepts tiny translate), add Icon::Laptop, NOTICE
  status: pending
- id: local-mark
  content: PlacementView::Local uses Icon::Laptop; update footer tests and doc comments
  status: pending
- id: heading-count
  content: Add ListHeading count/with_count with widget tests
  status: pending
- id: count-callers
  content: Sections, CHANNELS groups, ACTIVE/ARCHIVED use the count; terminal tests
  status: pending
- id: desktop-count-test
  content: 'Desktop snapshot test: heading counts shown in the window'
  status: pending
- id: dead-lead-icons
  content: Remove lead icon tabs and agents-bar icon-tab code on desktop and terminal
  status: pending
- id: docs
  content: STYLEGUIDE, icon-shortlist and changelog.d entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, file sizes, crate tests, merge main, git_ship
  status: pending
---

# App shell leftovers: local icon, ListHeading count, dead title-bar icon code

Give the footer's "local" its own Carbon laptop icon, move the left panel's ad hoc section count into the shared ListHeading and use it on the headings that fold away a list, and delete the title-bar icon-tab layout that only the old agents tab bar fed.

## Todos

- [ ] Vendor Carbon laptop (generator accepts tiny translate), add Icon::Laptop, NOTICE
- [ ] PlacementView::Local uses Icon::Laptop; update footer tests and doc comments
- [ ] Add ListHeading count/with_count with widget tests
- [ ] Sections, CHANNELS groups, ACTIVE/ARCHIVED use the count; terminal tests
- [ ] Desktop snapshot test: heading counts shown in the window
- [ ] Remove lead icon tabs and agents-bar icon-tab code on desktop and terminal
- [ ] STYLEGUIDE, icon-shortlist and changelog.d entry
- [ ] fmt, clippy -D warnings, file sizes, crate tests, merge main, git_ship

<!-- end of generated header: edit below -->

## Where things stand

The branch `aura/app-shell-leftovers-rus251` already sits on main at 55e99b32, with the Carbon icon follow-ups merged. All work is under `repos/aura-harness`. None of it touches the native chat (`aura-desktop/src/chat`, the chat renderer), which is RUS250's.

- **Footer "local".** `PlacementView::mark` in `crates/ui/aura-ui/src/host.rs` draws `Icon::Home`, the same house the dock's Home cell uses.
- **ListHeading count.** The rus237 changelog says the left panel's folded sections show "the standard list heading with a chevron and a count". But `ListHeading` (`crates/ui/aura-ui-widgets/src/components/list_heading.rs`) has no count. `renderer/agents/sections.rs::section_heading` paints the count over the heading afterwards, and hides it once the label passes half the row. The STYLEGUIDE's "List headings" entry says nothing about a count.
- **Dead title-bar icon code.** The agents panel now has a HOME title drawn by the shared `PanelHeader` (`renderer/agents/mod.rs::agents_header`, `Tabs::untabbed`). Nothing builds the lead icon tabs anymore (ARCHIVE's box and the INTEGRATIONS plug before BENCH's wrench), and no agents bar has an icon tab. Even so, the whole path is still there: `Tabs::lead_icons`, `bar_end_led`, `BarEnd::leads`, the leads in `header/draw.rs::BarParts::new`, `PaneChrome::lead_icon_tabs`, and on the desktop `TabStrip::lead_icons` with three tests built on a BENCH or lead-icon agents bar that can no longer occur. HOST's computer (`SidePanelTab::Host`, via `renderer/sandbox.rs`) is the one live icon tab, and it stays.

## 1. A laptop for "local"

**Choice: Carbon's `laptop`, as a new `Icon::Laptop`.** It reads as "this machine" and is different from Home's house and from HOST's `screen` (`Icon::Computer`). Its terminal glyph is `💻`. That glyph is two columns wide, as an emoji, so the local mark takes the same two columns as the cloud's `☁ `. A front end that draws icons gets `"\u{10F01F} "`, appended after `Submenu` so no codepoint moves. This follows the other two-column icons (`📦`, `🔧`, `🔌`).

- **Vendoring.** Carbon's `laptop.svg` puts `transform="translate(0 .005)"` on its first path, and `scripts/gen_carbon_icons.mjs` rejects any transform. I'll teach `paths()` to accept a `translate(x y)` whose offsets are both at most 0.01 units and drop it, because that is 0.005 px at 16 px. Any larger transform still throws. Then I add `["LAPTOP", "laptop"]` to the end of `ICONS` and run `node repos/aura-harness/scripts/gen_carbon_icons.mjs`. The network and node 24 are available here. I'll check with `git diff` that `carbon.rs` only gains the `LAPTOP` constant and that `LICENSE` is unchanged.
- **`crates/ui/aura-ui/src/icon/mod.rs`.** Add the variant (doc `/// This machine, where a local agent runs (laptop)`) and add it to `ALL`, which grows to 32. Fill in each match: `fallback` `"💻"`, `hosted` `"\u{10F01F} "`, `carbon_name` `"laptop"`, `data` `carbon::LAPTOP`. Change `Home`'s doc to say it is the Home app only.
- **`assets/carbon/NOTICE.md`.** List `laptop`. In "Changes", note that a sub-hundredth-unit `translate` (Carbon's `laptop`) is dropped. The `every_carbon_name_is_in_the_notice` test checks this.
- **`host.rs`.** `Local => Icon::Laptop.glyph(hosted).to_owned()`, with the doc updated.
- **Tests.** In `icon/tests.rs`, check that `Laptop` takes U+10F01F after `Submenu`, that its fallback is `💻`, and that its hosted form ends in a blank. In `host.rs`, check that the local mark is the laptop and never Home's codepoint, hosted or not. In the terminal, update everything that reads `⌂ local`: `app/host_tab/tests.rs` (`switch_label` is now `"💻 local"`), and `renderer/tests/placement_switch.rs`, `context_panel.rs`, `input_overlays.rs`, `notifications.rs`, `status_line.rs` and `terminal_pane.rs`. `support::find_cell` matches one char per cell, so these tests look the label up by `local` and step back two cells to the icon. The lit span widens by one column. I'll also add a case to `renderer/tests/hosted_icons.rs`: with host icons on, the footer holds `Icon::Laptop` in place and the dock holds `Icon::Home`.
- **Docs.** Update the doc comments that draw the footer (`app/host_tab/mod.rs`, `renderer/context_indicator.rs`, `renderer/context_popup.rs`). In the STYLEGUIDE, the footer examples at about lines 805 and 837 and the Placement switch entry at about 1105 become `💻 local`, with a sentence that local is `Icon::Laptop` (Carbon's `laptop`) and not Home's house. In `docs/icon-shortlist.md`, add `Laptop` to the icon list and a short note recording the choice and why: not `home`, which is the dock's Home, and not `screen`, which is HOST.

## 2. The count belongs to ListHeading

**Component (`aura-ui-widgets`).** I'll add `pub count: Option<usize>` and `#[must_use] pub fn with_count(self, count: usize) -> Self` to `ListHeading`.

- A foldable heading passes the count as `list_row`'s `time` argument. It then ends in ` 12 ` in `cell.time` (muted, on the row's fill), and the label is cut to make room. That draws exactly what `section_heading` draws today (`" ▾  AGENTS       12 "` at 20 columns), but with the label cut instead of the count dropped.
- A plain heading gets the same end through a small `plain_title` helper: the label is cut to the room left and the count sits one inset from the right in `muted`.
- A heading being edited draws no count, because the typed name takes the row.
- I'll update the module doc and its text sketch.
- Tests in `list_heading/tests.rs`: a foldable and a plain heading end in their count; a long label is cut so the count stays; hover fills under the count; an edited heading shows no count. `list_heading.rs` grows to about 300 lines, under the 500-line limit.

**Which headings show one.** A count goes on the headings that fold a whole list away, so a folded heading says how much it hides. Day headings and INFO's sections don't get one: a day is a date, and INFO's MEMBERS already says `N agents`. The vault's plain headings stay as they are.

- **The left panel's sections.** In `renderer/agents/sections.rs`, `section_heading` becomes `ListHeading::foldable(..).with_count(count)` written with `set_line`, and the hand-placed count, `display_width`, `ROW_INSET` and `Style` go. The existing `a_heading_shows_its_chevron_label_and_count` test and `renderer/tests/section_headings.rs::a_heading_counts_its_list` should pass unchanged.
- **CHANNELS' groups.** Add `App::channel_group_count(id) -> usize` in `app/apps/channels/rows.rs`. It counts the listed channels whose group is `id`, so archived channels don't count. `renderer/agents/channels.rs::list_row` sets `.with_count(..)`.
- **MEMBERS' ACTIVE and ARCHIVED.** In `renderer/channel_archive.rs`, `section` takes the count: `channel.members.len()` for ACTIVE and `channel.archived_members.len()` for ARCHIVED.
- **Terminal tests.** A folded CHANNELS group ends in its channel count. ACTIVE and ARCHIVED end in theirs.
- **Desktop.** The desktop paints these lists from their views through the same `PaneView::draw`, and the sections from the grid. A test in `shell/snapshot/panel_lists.rs` (or `panel_rest.rs` if that one is near 500 lines) uses `find_text` and `shown_row` to check that, with hosted icons, a section heading and a channel group heading show their count in the window, in the same columns as in the terminal.
- **Docs.** The STYLEGUIDE's "List headings" entry, the Channel Groups section and its sketch, and the MEMBERS docs say where a count goes: right end, `muted`, one inset from the border.

## 3. Removing the dead icon-tab layout

Only the lead-icon path and the agents-bar icon-tab assumptions go. `icon_tab`, `icon_box`, `boxed_size` and `icon_in` all still serve HOST, the expand box and the window tab bar, so they stay.

- **Desktop `chrome/tabs/mod.rs`.**
  - Drop `TabStrip::lead_icons`.
  - `place_icons` becomes `place_icon`, which places only `pane.icon_tab`.
  - `icons()` and `boxes()` chain just `self.icon`.
  - Remove the ARCHIVE, INTEGRATIONS and BENCH wording from the docs.
- **Desktop `chrome/tabs/draw.rs`.** Draw `self.icon` only. The icon is `side.icon()` for a side tab, else `Icon::Computer`.
- **Desktop `chrome/mod.rs`.** The module doc says only HOST's computer is drawn as an icon tab.
- **Desktop `chrome/tests.rs`.**
  - Delete `agents_with_bench`, `benchs_wrench_is_a_square_tab_box_at_the_agents_bars_right_end`, `the_integrations_plug_is_a_box_just_left_of_benchs_wrench` and `the_archive_box_is_the_first_of_three_icon_boxes`.
  - Rewrite `the_icon_tabs_hold_carbon_icons_in_their_middles` on the side bar's HOST tab, which keeps the check that a Carbon icon is centred in its box.
  - Drop `lead_icon_tabs` from the `pane` fixture there and in `chrome/tabs/tests.rs`.
- **Terminal producer, dead with it.**
  - Remove `PaneChrome::lead_icon_tabs` (`app/panes.rs`), so `tab_order` is tabs then `icon_tab`, and fix the `icon_tab` doc to HOST only.
  - Remove `Tabs::lead_icons` (`renderer/tabs/mod.rs`); `icons()` yields `icon_tab` only, and `IconTab`'s doc loses the wrench.
  - Fold `bar_end_led` into `bar_end` and drop `BarEnd::leads` (`renderer/header/mod.rs`), with `lay_out_end` taking `Option<u16>`.
  - Drop the leads chain in `header/draw.rs`, and remove the field from `PanelHeader::chrome`.
  - Delete `impl HostTab for AgentsTab` only if the build shows nothing uses it.

Item 3 changes no behaviour. The HOST icon-tab tests on both sides (`hosts_icon_is_a_square_tab_box_left_of_the_star_box`, `renderer/header/tests.rs`, `renderer/tabs/tests.rs`) must keep passing.

## Changelog, checks and shipping

I'll write `repos/aura-harness/changelog.d/app-shell-leftovers-rus251.md`:

- **Added:** `Icon::Laptop`, `ListHeading::count` and `with_count`.
- **Changed:** the footer's local mark, and the counts on sections, CHANNELS groups, and ACTIVE and ARCHIVED.
- **Removed:** `PaneChrome::lead_icon_tabs`, the lead icon tabs and `bar_end_led`.

Then, from `repos/aura-harness`, I'll run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, and `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`. No dependency changes, so hakari is untouched. I'll merge main and rerun if main moved, then `git_ship`. Zid, user id and sign-in date on Profile stay out: they wait on app core.

## Risks

- A footer that is one column wider can push the placement switch out on narrow footers that only just fit. The switch already gives way before the context ring, so the footer tests at 120 columns should only shift by a column.
- Rerunning the generator rewrites `carbon.rs` whole. If jsDelivr serves anything different for the pinned 11.92.0, the diff check catches it before the commit.
