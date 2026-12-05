---
name: External-link icon as a bare arrow
overview: Swap the outline behind `Icon::Launch` from Carbon's `launch` (an arrow out of a box) to Carbon's `arrow--up-right` (a bare ↗), so the desktop draws a plain arrow everywhere the external-link icon appears, with tests, docs and a changelog fragment.
created_at: 2026-12-05T00:45:44Z
author: a1627a39d908929650646e4e46452e6a8ccf507a1289d16f18416818bb7bffa5
model: claude/claude-opus-5-5
machine: aura-rus411-a162
todos:
- id: branch
  content: Start a fresh branch with git_start_task
  status: pending
- id: outline
  content: Swap Icon::Launch's outline to Carbon arrow--up-right (generator, carbon.rs, mod.rs, NOTICE.md)
  status: pending
- id: tests
  content: Add aura-ui outline test and aura-desktop raster test; update the launch test's carbon name
  status: pending
- id: docs
  content: Update design-system.md and STYLEGUIDE.md wording, add changelog fragment
  status: pending
- id: checks
  content: Run fmt, focused tests, clippy and file-size check
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship
  status: pending
---

# External-link icon as a bare arrow

Swap the outline behind `Icon::Launch` from Carbon's `launch` (an arrow out of a box) to Carbon's `arrow--up-right` (a bare ↗), so the desktop draws a plain arrow everywhere the external-link icon appears, with tests, docs and a changelog fragment.

## Todos

- [ ] Start a fresh branch with git_start_task
- [ ] Swap Icon::Launch's outline to Carbon arrow--up-right (generator, carbon.rs, mod.rs, NOTICE.md)
- [ ] Add aura-ui outline test and aura-desktop raster test; update the launch test's carbon name
- [ ] Update design-system.md and STYLEGUIDE.md wording, add changelog fragment
- [ ] Run fmt, focused tests, clippy and file-size check
- [ ] Ship through the merge queue with git_ship

<!-- end of generated header: edit below -->

## How the icon is drawn today

Every external-link arrow in the app is `Icon::Launch` in `crates/ui/aura-ui/src/icon/mod.rs`: QUEUE's row button (`aura-ui-terminal/src/renderer/channel_queue/rows.rs`) and the entry modal's `Open PR` / `Open branch` buttons (`channel_queue/modal.rs`). A terminal writes its fallback `↗`, which is already a bare arrow. The desktop writes the private-use codepoint U+10F025 and fills `Icon::segments()`, which come from `carbon::LAUNCH` in `src/icon/carbon.rs`: Carbon's `launch`, a box with an arrow leaving its top-right corner. That box is what the screenshot shows.

So the whole change is the outline. Swapping the path data behind `Icon::Launch` changes every place at once, and the button's size, colour, hover, click target and behaviour stay as they are, because they all live in the button and cell code, not in the outline.

## The new outline

Carbon 11.92.0, the version we already pin, ships `arrow--up-right` at 32 units as one plain path (checked against jsDelivr):

```text
M10 6 10 8 22.59 8 6 24.59 7.41 26 24 9.41 24 22 26 22 26 6 10 6z
```

It has the same 2-unit strokes as the rest of the set and sits on the same 32-unit grid, so it is drawn at the same icon size (16 px at the default font) and gets the same pixel-snapping nudge as every other icon. The arrow now fills the square the box used to, the way Carbon's other arrows do.

Decision: keep the variant name `Icon::Launch`. Icons are named by meaning ("opens a page outside the app"), the codepoint U+10F025 stays put so a terminal icon font still maps it, and no call site in QUEUE (where RUS408 is working) has to change. Only its Carbon name and data change.

## Changes

- `scripts/gen_carbon_icons.mjs`: replace `["LAUNCH", "launch"]` with `["ARROW_UP_RIGHT", "arrow--up-right"]`.
- `crates/ui/aura-ui/src/icon/carbon.rs`: regenerate with `node repos/aura-harness/scripts/gen_carbon_icons.mjs` if node and the network are there, and check the diff touches only this one constant. Otherwise edit by hand to what the script writes: `/// Carbon's \`arrow--up-right\`.` and `pub(super) const ARROW_UP_RIGHT: &[&str] = &["…"];` with the path above, then `cargo fmt`.
- `crates/ui/aura-ui/src/icon/mod.rs`: change `carbon_name` to `"arrow--up-right"`, `data` to `carbon::ARROW_UP_RIGHT`, and the doc comment on `Launch` to say it is Carbon's `arrow--up-right`, a bare arrow with no box.
- `crates/ui/aura-ui/assets/carbon/NOTICE.md`: replace `launch` with `arrow--up-right` in the list. The existing test `every_carbon_name_is_in_the_notice` enforces this.

## Tests

- In `crates/ui/aura-ui/src/icon/tests.rs`, update `the_launch_arrow_is_appended_after_the_activity_pulse_one_column_wide` so `carbon_name()` is `"arrow--up-right"`. Add `the_external_link_icon_is_a_bare_arrow`. It should check that `Icon::Launch.segments()` equals `parse` of the path above. It should also check that the outline has exactly one subpath (one `MoveTo`, so there is no second shape for a box), that its points stay within 6..=26 on both axes, and that its corner is at the top right, (26, 6).
- In `crates/surface/aura-desktop/src/shapes/icon.rs` tests (431 lines, room for this), add `the_external_link_icon_draws_an_arrow_and_no_box`. It should stamp `Icon::Launch` at 32 px with `icon_in` and read pixels with the existing `coverage` helper. The arrowhead's corner (25, 7) and the shaft's middle (15, 15) should be inked. The pixels where the old box's sides were, (4, 16) on the left, (16, 27) at the bottom and (27, 22) on the right, should be empty.
- The existing tests in `aura-desktop`'s `shell/pointer/tests/queue_details.rs` and `aura-ui-terminal`'s `channel_queue_details.rs` find the arrow by `Icon::Launch.hosted()` / `fallback()`. They need no change and confirm the click behaviour is kept.

## Docs and changelog

- `docs/design-system.md` (around line 458): `Icon::Launch` becomes "Carbon's `arrow--up-right`, a bare ↗ with no box, `↗` in a terminal".
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around line 851): change the same wording in QUEUE's arrow entry.
- Add `repos/aura-harness/changelog.d/<branch tail>.md`, named after the branch `git_start_task` makes. It gets a `### …` heading and a `##### Changed` entry saying the external-link arrow (QUEUE rows, the entry modal's Open PR and Open branch buttons) is now a bare ↗ with no box on the desktop.

## Checks

Run the following from `repos/aura-harness`:

- `cargo fmt`
- `cargo test -p aura-ui icon::`
- `cargo test -p aura-desktop shapes::icon`
- `cargo test -p aura-desktop queue_details`
- `cargo test -p aura-ui-terminal channel_queue`
- `cargo clippy -p aura-ui -p aura-desktop --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`

Then `git_ship`.
