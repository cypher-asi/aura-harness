---
name: Chat identifiers in secondary terminal text
overview: 'Show agent codes and names, file paths, branch names, commit hashes, queue ids, PR numbers and inline code in chat prose as secondary terminal text: monospace in the `secondary` gray. Today agent codes are teal links and inline code sits on a shaded cell. Detection must leave ordinary prose alone, and clickable codes stay clickable.'
created_at: 2026-12-04T20:45:47Z
author: 90271fb7a0f66e821081863aeab514d6c060d8dab3907d3c653851d7a1bde299
model: claude/claude-opus-5-5
machine: aura-rus401-9027
todos:
- id: token
  content: Add TERMINAL_MARK, design::terminal_text and is_terminal_text in aura-ui-widgets with unit tests
  status: pending
- id: marker-swap
  content: Replace is_inline_code (bg==surface) with is_terminal_text in prose.rs, doc.rs, text.rs Measure, codes.rs; inline code_style uses terminal_text
  status: pending
- id: clear-mark
  content: Clear TERMINAL_MARK in collect_content_runs and view.rs draw; test it
  status: pending
- id: detector
  content: Write markdown/identifiers.rs pattern detector with table-driven tests incl. look-alikes
  status: pending
- id: parser-hook
  content: Route inline parser literal pushes through push_literal to style identifiers pre-wrap; parser test
  status: pending
- id: names
  content: Extend AgentCodes with distinctive unique agent names in find_in and fingerprint; tests
  status: pending
- id: grid-pass
  content: Rework chat_lines/codes.rs to range-based terminal-text linking with grid-measure fallback; tests
  status: pending
- id: doc-pass
  content: Rework chat_lines/doc/codes.rs the same way; new doc codes tests file
  status: pending
- id: fix-tests
  content: Update accent and surface assertions in renderer, inbox and desktop hover tests
  status: pending
- id: docs
  content: Update STYLEGUIDE.md, design-system.md and add changelog.d entry
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, crate tests, file-size check, then git_ship
  status: pending
---

# Chat identifiers in secondary terminal text

Show agent codes and names, file paths, branch names, commit hashes, queue ids, PR numbers and inline code in chat prose as secondary terminal text: monospace in the `secondary` gray. Today agent codes are teal links and inline code sits on a shaded cell. Detection must leave ordinary prose alone, and clickable codes stay clickable.

## Todos

- [ ] Add TERMINAL_MARK, design::terminal_text and is_terminal_text in aura-ui-widgets with unit tests
- [ ] Replace is_inline_code (bg==surface) with is_terminal_text in prose.rs, doc.rs, text.rs Measure, codes.rs; inline code_style uses terminal_text
- [ ] Clear TERMINAL_MARK in collect_content_runs and view.rs draw; test it
- [ ] Write markdown/identifiers.rs pattern detector with table-driven tests incl. look-alikes
- [ ] Route inline parser literal pushes through push_literal to style identifiers pre-wrap; parser test
- [ ] Extend AgentCodes with distinctive unique agent names in find_in and fingerprint; tests
- [ ] Rework chat_lines/codes.rs to range-based terminal-text linking with grid-measure fallback; tests
- [ ] Rework chat_lines/doc/codes.rs the same way; new doc codes tests file
- [ ] Update accent and surface assertions in renderer, inbox and desktop hover tests
- [ ] Update STYLEGUIDE.md, design-system.md and add changelog.d entry
- [ ] Run fmt, clippy -D warnings, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## How it works today

Chat text in `crates/ui/aura-ui-terminal` goes through two pipelines that start from the same markdown inline parser (`renderer/markdown/inline.rs`, `parse_linked`):

- **The grid** (the terminal, plus grid prose on the desktop) lays out and wraps the lines first. `renderer/chat_lines/codes.rs` (`link_agent_codes`) then cuts known agent codes out of prose rows, colours them `colors.success` (the teal accent) and adds `LinkHit`s to `aura-agent:<id>`.
- **The native chat** (`renderer/chat_lines/doc/codes.rs`, `link_codes`) builds `view::chat` elements. The desktop draws those itself and colours codes the same accent.

Inline code is `base.bg(colors.surface)` (`code_style`), and the shade doubles as the marker. `is_inline_code` (`bg == surface`) decides three things: which spans `Measure::width` measures by grid columns, which runs `pack_prose`/`prose_columns` keep monospace (`ProseRow.code`), and which spans `style_of` flags `SpanStyle.code` (so the desktop sets them in `Family::Mono`).

Wrapping measures text by its style, so anything that changes face (monospace or proportional) has to be styled **before** the wrap. That rules out the current post-layout restyling for anything except colour.

## The style: one token, one marker

The new design token goes in `crates/ui/aura-ui-widgets/src/design.rs`:

```rust
/// Identifiers and inline code in prose: the terminal face in the
/// secondary gray, as the chat's system lines read.
pub fn terminal_text(theme: &Theme, rest: Style) -> Style {
    rest.fg(theme.colors.secondary).underline_color(TERMINAL_MARK)
}
pub fn is_terminal_text(style: Style) -> bool {
    style.underline_color == Some(TERMINAL_MARK)
}
```

`TERMINAL_MARK` (`Color::Rgb(0, 1, 5)`) sits next to `CONTENT_MARK` and `ICON_MARK` in `components/list_row/cells.rs` and is exported from `components`. It marks a cell; it is not a colour anyone sees. It replaces the `surface` shade as the "terminal face" marker:

- `markdown::is_inline_code` is replaced by `design::is_terminal_text` in `chat_panel/prose.rs` (3 uses), `markdown/doc.rs` (`style_of`), `chat_lines/codes.rs`, and `text.rs` (`Measure::width`). `Measure::prose` drops its theme argument and the stored surface colour (4 call sites).
- `inline.rs` `code_style` becomes `design::terminal_text(theme, base)`, so inline code loses its shade.
- `app/prose.rs` gets `clear_terminal_marks(buffer)`, called from `collect_content_runs` (every frame) and from `view.rs` `draw`. A terminal never receives the mark, and a hovered link's underline takes the cell's own grey instead of the marker value. Nothing reads the mark from the buffer: monospace columns reach the desktop through `ProseRow.code`, which comes from the line styles.

## Pattern identifiers, styled before the wrap

A new pure module, `renderer/markdown/identifiers.rs`, has `identifier_ranges(text: &str) -> Vec<Range<usize>>`. It splits text on whitespace, trims surrounding punctuation (`( [ " '` before; `. , ; : ! ? ) ] " '` after), and accepts a token only if it is one of these:

- **Queue id:** lowercase `q` followed by 2 or more digits (`q1061`).
- **PR or issue number:** `#` followed by 2 or more digits (`#424`).
- **Commit hash:** 7 to 40 (or 64) lowercase hex characters, with at least one digit and at least one letter, and not scientific notation such as `1e10000`.
- **Path or branch:** characters from `[A-Za-z0-9._~@+/-]`, an optional `:line[:col]` suffix, and no `://`.
  - With a `/`: it needs at least one letter, and one of these: a `/`, `./`, `../` or `~/` start; a trailing `/`; two or more slashes; an extension on the last segment; or a segment containing `-`, `_`, or both a lowercase letter and a digit (`aura/chat-ids-rus401`).
  - Without a `/`: `stem.ext` with a known file extension (rs, toml, md, json, yaml/yml, lock, ts/tsx/js/jsx, py, sh, txt, html, css, go, c/h/cpp, sql, png/jpg/svg, pdf, csv, log, proto, wasm), or a dotfile such as `.gitignore`.

In `inline.rs`, every literal push (both the flush in `inline_at` and the one at the end of `parse`) goes through a new `push_literal`. Outside a link, and when the span isn't already terminal text, it pushes each identifier range in `terminal_text(theme, style)` and the rest unchanged. Link labels, bare URLs, code blocks and tables are untouched, as are system lines, which skip the parser.

## Agent codes and names, linked after the wrap

Agent codes need the app's knowledge (`AgentCodes`), and that isn't available inside the parser, so they stay a post-layout pass. `app/agent_links` (with a new `names.rs` if `mod.rs` grows too long) extends `AgentCodes`:

- It also stores the names of known agents that contain a digit (`rust-engineer #401`), case-sensitive, dropping any name two agents share. The fingerprint includes the names.
- `find_in` returns the code and name ranges merged and sorted, longest first where two overlap. A name needs a boundary on both sides, as codes do.

`chat_lines/codes.rs` (grid) and `chat_lines/doc/codes.rs` (native) then work on the line's whole text instead of one span at a time:

- A found range is accepted unless it overlaps a web link, or touches a terminal-text span that runs past the range. So a code inside a longer inline code span or path stays plain. A code that is the whole of a backticked span, or a name whose `#401` the parser already styled, is linked.
- Each accepted range is split out across the spans it covers. Pieces that aren't terminal text yet get `terminal_text`, and one link is pushed per range. On the grid with a proportional measure (`!measure.is_grid()`), pieces get only the `secondary` colour and no mark, so the widths the lines wrapped at still hold. The desktop chat is native, so this fallback hardly ever runs. Running the pass twice still changes nothing, because of the existing check for overlap with links already on the line.
- `Layout` hands the measure to `link_agent_codes` along with the theme.

Hover: on the grid, `underline_hovered` underlines in the cell's own colour once the mark is cleared. On the desktop, `chat/hover.rs` underlines in the run's colour. Both are now secondary, and clicks still open the agent.

## Decisions

- The colour is `colors.secondary`, as asked; it is the same grey as `muted` in cyber and day. The terminal face means monospace on the desktop. In a terminal everything is already monospace, so only the colour changes there.
- Inline code drops its `surface` shade and matches the other identifiers, as the brief asks.
- `TERMINAL_MARK` is a cell marker like `CONTENT_MARK`, not a palette colour, and is cleared before a terminal draws.
- Only known agent codes are styled. Code-shaped words such as `GPT4`, `SHA256` or `ABC12` stay prose. Names are matched only when they contain a digit, so names that are plain words ("Reviewer") are never caught in prose.
- PR numbers and queue ids need two or more digits, so `#1` and `q1` stay prose.
- Identifier styling lives in the inline parser, so it applies to all markdown the app draws (chat, inbox, plan docs, tool output), not just chat messages.
- `design::agent_link_style` (agent links on QUEUE rows and in info rows, which light up in the accent on hover) is left alone, since it is outside the chat.
- Known limit: on the grid, a name or path that wraps across two rows is checked row by row.

## Tests

- `markdown/tests/identifiers.rs` (new, table-driven) covers each kind: `crates/ui/aura-ui-terminal/src/lib.rs`, `src/lib.rs:42`, `Cargo.toml`, `./scripts/x.sh`, `~/code`, `.gitignore`, `docs/`, `aura/chat-ids-rus401`, `6f1c3aa`, a 40-character hash, `q1061`, `#424`, and `(q1061),` with its punctuation trimmed. It also covers look-alikes that must stay prose: `and/or`, `either/or`, `TCP/IP`, `1/2`, `24/7`, `2024/01/02`, `w/o`, `e.g.`, `i.e.`, `example.com`, `3.14`, `v1.2.3`, `facade`, `decade`, `1234567`, `1e10000`, `Q4`, `q1`, `#1`, `RUS386/RUS387`, `well-known`, `aura-ui-terminal`, and a bare `https://…` URL (which stays a link).
- An inline parser test checks that paths and inline code come out as terminal text in `secondary`, prose keeps its style, and a link label is not restyled. The old `bg == surface` assertions in `markdown/tests/inline.rs` and `inbox/tests.rs` are updated.
- `chat_lines/codes.rs` tests: codes and names become secondary terminal-text links, never `success`; a second run changes nothing; a code inside longer inline code stays plain; a backticked code is linked; a name over an already-styled `#401` is linked.
- New `chat_lines/doc/codes_tests.rs` tests the same rules for native spans (`code == true`, fg `secondary`), because `doc/tests.rs` is at 488 lines. The existing accent assertion moves there.
- `agent_links/tests.rs`: names are found; names without a digit, shared names and names without a boundary are ignored.
- `design.rs` and `app/prose.rs` unit tests cover the token and the clearing.
- `renderer/tests/agent_code_links.rs`: a known code is drawn in `secondary`. On hover it is underlined, with no marker left in the cell. Unknown codes and codes in code blocks stay plain.
- `aura-desktop` `chat/hover/tests.rs`: an agent code under the pointer is underlined in the secondary grey.

## Docs and shipping

- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: update the Agent codes bullet and the Replies inline-code bullet, and add an Identifiers bullet listing the kinds.
- `docs/design-system.md`: add a `terminal_text` row to the colour-role table.
- Add `repos/aura-harness/changelog.d/chat-identifiers-in-secondary-terminal-t-rus401.md`.
- The work is on the current task branch `aura/chat-identifiers-in-secondary-terminal-t-rus401`.
- Before `git_ship`, run from `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets -p aura-ui-terminal`, `cargo test -p aura-desktop chat::`, and `bash scripts/check_file_size.sh`.
