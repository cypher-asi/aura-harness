---
name: 'Chat code blocks: no overflow, easy copy'
overview: Desktop chat code blocks lay lines out at infinite width with no clip, so long lines spill past the box and the panel. Make each block a horizontally scrolling window with a styled thumb and a hover-lit copy control; the terminal UI already wraps inside its frame and is left as is.
created_at: 2026-12-09T06:39:15Z
author: 1043e1198f3e9be8b6ed3483c405ae79ab3258a59e925311ea331dbad572b42b
model: claude/claude-opus-5-5
machine: aura-rus768-1043
todos:
- id: paint
  content: Clip and scroll code lines in chat/code, CodeScrolls, spots, thumb
  status: pending
- id: hits
  content: Text spot scroll origin in hits, selection light, hover
  status: pending
- id: pointer
  content: Wheel, Shift+wheel and thumb drag in shell/pointer; copy hover look
  status: pending
- id: tests
  content: 'Tests: long line contained, scroll clamps, copy exact, selection'
  status: pending
- id: docs
  content: Docs + changelog; fmt, clippy, tests, file sizes; ship
  status: pending
---

# Chat code blocks: no overflow, easy copy

Desktop chat code blocks lay lines out at infinite width with no clip, so long lines spill past the box and the panel. Make each block a horizontally scrolling window with a styled thumb and a hover-lit copy control; the terminal UI already wraps inside its frame and is left as is.

## Todos

- [ ] Clip and scroll code lines in chat/code, CodeScrolls, spots, thumb
- [ ] Text spot scroll origin in hits, selection light, hover
- [ ] Wheel, Shift+wheel and thumb drag in shell/pointer; copy hover look
- [ ] Tests: long line contained, scroll clamps, copy exact, selection
- [ ] Docs + changelog; fmt, clippy, tests, file sizes; ship

<!-- end of generated header: edit below -->

## Finding

- `aura-desktop/src/chat/code.rs` writes each code line with `Spacing::mono()` (width `f32::INFINITY`) and never clips, so a long command, wide table output or long URL draws past the box and over the panels beside the chat. Reproduced in a test that paints such a reply and finds glyph quads right of the box.
- The terminal UI's `CodeBlock` (aura-ui-widgets) already wraps lines inside its frame, marks wrapped rows so a copy joins them back, and has a copy button. Tool output in the desktop chat is drawn from those terminal rows (`Element::Mono`), so it is contained too. A cell grid has no sub-panel horizontal scrolling, so the terminal keeps wrapping (decision recorded in docs).

## Desktop change (aura-desktop only, no zui edits)

- `chat/code/` module: paint code lines at `left + inset - scroll`, clip their glyph quads to the box's text window, record a `CodeArea` spot (overflow, thumb travel) and, when it overflows, a `CodeThumb` spot and a 6 px pill thumb (3 px corners) in the bottom padding: `color.line` at rest, `color.accent` hovered or dragged.
- `CodeScrolls` (per block and element, clamped to the overflow) owned by `ChatPainter`, read through `Pen`; a change drops that block's kept paint so it repaints.
- Text spots of code lines carry `scroll: Some(px)`: hits, selection shading and caret math use the layout's origin and stay inside the window.
- Copy control: hover fill `color.hover` with 3 px corners and the icon in `text-strong`; copied check stays accent. Copies `CodeView::copy` (the exact source).
- Pointer: horizontal wheel/trackpad or Shift+wheel over an overflowing block scrolls it; dragging the thumb scrolls it.

## Tests

- A long single-line command, wide table-like output and a long URL: every glyph stays inside the box, before and after scrolling to the end.
- Copy button yields the exact source (tabs, trailing spaces, long line), and selecting text inside a scrolled block copies the right text.
- Wheel, Shift+wheel and thumb drag move the block and clamp at its ends.
