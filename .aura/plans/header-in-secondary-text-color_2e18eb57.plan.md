---
name: Header in secondary text color
overview: Draw the whole `@ name · time` header over coordinator replies and agent posts in the theme's secondary text color, with the name no longer bold, and test the colors at the line and on screen.
created_at: 2026-12-02T05:58:14Z
author: 2dbb48ab653997adc342bd7fc9733b8995e3382c69ac386699c327bd2a5afe85
model: claude/claude-opus-5-5
machine: aura-rus222-2dbb
todos:
- id: branch
  content: Start a fresh task branch from main (q701 already merged)
  status: pending
- id: color
  content: Style the whole header in theme.colors.secondary, sender not bold
  status: pending
- id: tests
  content: Update header_tests color test (cyber and matrix) and add a screen cell-color test
  status: pending
- id: verify
  content: fmt, clippy, aura-ui-terminal tests, file sizes, changelog fragment
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Header in secondary text color

Draw the whole `@ name · time` header over coordinator replies and agent posts in the theme's secondary text color, with the name no longer bold, and test the colors at the line and on screen.

## Todos

- [ ] Start a fresh task branch from main (q701 already merged)
- [ ] Style the whole header in theme.colors.secondary, sender not bold
- [ ] Update header_tests color test (cyber and matrix) and add a screen cell-color test
- [ ] fmt, clippy, aura-ui-terminal tests, file sizes, changelog fragment
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

The first header change (q701) has merged into `main`, so this work goes on a fresh branch from `main` rather than on the old one. The header is built in one place, `header_line` in `crates/ui/aura-ui-terminal/src/renderer/chat_lines/header.rs`. Coordinator replies and agent posts (`@ RE36 ↩ · 2m ago`) both use it. The desktop app paints the same cells the terminal renderer produces, so a change there covers both front ends.

Today every span of the line is `theme.colors.muted`, with the sender also bold. In the cyber theme, which both front ends use by default, `muted` and `secondary` are the same gray (#808080). So the colour itself is not what makes the name stand out: bold is. The desktop draws bold text at a heavier font weight, and heavier gray strokes look brighter than the rest of the line. In other themes (matrix) `muted` and `secondary` differ, so `muted` was also the wrong colour by name.

## The change

- `header_line` styles all three spans (`@ `, the sender, ` · time`) with `theme.colors.secondary`, so the whole line is one colour in every theme.
- The sender is no longer bold. The user asked for the name to stop standing out, and keeping bold would leave the line looking the same, because the colour is unchanged in the default theme. That matches the user's "unless that looks wrong" exception. If bold is wanted back, it is a one-line change.
- The user's own posts keep their `You` label, as before.

## Tests

- In `chat_lines/header_tests.rs`, replace `the_header_is_muted_with_only_the_sender_in_bold` with a test that lays out a coordinator reply and an agent post. It checks that every span of each header line uses `theme.colors.secondary` and none is bold, using the matrix theme too, where `secondary` differs from `muted`.
- In `renderer/tests/chat_headers.rs`, add a screen test. It renders the channel chat to a buffer and checks that every non-blank cell of the header row has `fg == secondary` and is not bold. Those cells are what the desktop paints.

## Shipping

Run `cargo fmt`, clippy on the changed crates and the `aura-ui-terminal` tests, and confirm the file-size limits still hold. Add a changelog fragment for the new branch. Then ship through the merge queue and report whether it landed.
