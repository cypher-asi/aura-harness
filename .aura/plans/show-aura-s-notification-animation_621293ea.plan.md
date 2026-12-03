---
name: Show aura's notification animation
overview: 'Aura already has a notification animation: in the terminal UI the lowest right panel''s bottom border lifts, the notice fades in, holds, fades out, and the border drops back. The desktop app draws the same thing. The plan is to capture it headless as a GIF plus text frames, using a throwaway test that is never committed, and report where it lives and how to trigger it.'
created_at: 2026-12-02T02:40:59Z
author: dac5d3a053fab42c5c9aa92a4fba77053086ce7da575fee0832c289dc7babc36
model: claude/claude-opus-5-5
machine: aura-rus217-dac5
todos:
- id: scratch-test
  content: Add ignored scratch test notice_capture.rs that steps the notice with a 40 ms simulated clock and dumps frames
  status: pending
- id: run-capture
  content: Run the test with cargo and confirm frames cover open, fade in, hold, fade out, close
  status: pending
- id: render-gif
  content: Write render.py (PIL) to turn frames into notice.gif, a cropped GIF, and optionally mp4
  status: pending
- id: text-frames
  content: Extract key frames as cropped text with phase, time and fade colour notes
  status: pending
- id: cleanup
  content: Delete the scratch test and mod line; confirm git status is clean; no ship
  status: pending
- id: report
  content: Report location, timings, capture paths, text frames and local trigger steps to COO2
  status: pending
---

# Show aura's notification animation

Aura already has a notification animation: in the terminal UI the lowest right panel's bottom border lifts, the notice fades in, holds, fades out, and the border drops back. The desktop app draws the same thing. The plan is to capture it headless as a GIF plus text frames, using a throwaway test that is never committed, and report where it lives and how to trigger it.

## Todos

- [ ] Add ignored scratch test notice_capture.rs that steps the notice with a 40 ms simulated clock and dumps frames
- [ ] Run the test with cargo and confirm frames cover open, fade in, hold, fade out, close
- [ ] Write render.py (PIL) to turn frames into notice.gif, a cropped GIF, and optionally mp4
- [ ] Extract key frames as cropped text with phase, time and fade colour notes
- [ ] Delete the scratch test and mod line; confirm git status is clean; no ship
- [ ] Report location, timings, capture paths, text frames and local trigger steps to COO2

<!-- end of generated header: edit below -->

## What already exists

Aura has one real notification animation. It lives in the terminal UI crate, and the desktop app shows it too, because each desktop tab runs the same `aura_ui_terminal::App` (`tab.tui`) and only paints it on the GPU.

- **State machine:** `repos/aura-harness/crates/ui/aura-ui-terminal/src/app/notifications.rs`. The phases run Closed, Opening, Enter, Hold, Leave, Closing.
  - Opening: the panel border rises over `OPEN` = 200 ms. The rows are interpolated with `lerp`.
  - Enter: the words fade in over `FADE` = 160 ms.
  - Hold: the notice stays for `NOTIFICATION_TTL` = 4 s, or 6 s for errors. A notice that wraps past its rows is held until it has scrolled to the end, plus a 2 s tail.
  - Leave: the words fade out over 160 ms.
  - Closing: the border drops over 200 ms.
  - A notice posted while one is open waits in a queue, and the border stays up until the last one has gone. A notice posted while the band is closing fades straight back in.
- **Drawing:** `src/renderer/hud/notice.rs` (`carve_right`, `render_notice`, `render_slot`) takes the rows away from the lowest right panel (sandbox, or records). It then calls `render_band` in `crates/ui/aura-ui-widgets/src/components/notice.rs`. That draws the glyph (green `✓`, yellow `!` or red `✗`) and the word-wrapped text. It fades them with `animation::fade_in`, which blends each span's colour from the theme background towards its real colour.
- **Short notices** that fit on one line skip the band. They show at once at the right of the footer, with no fade. A long one with no right column visible waits 1.5 s, then scrolls left at 16 columns a second.
- **Pacing:** the terminal ticks every 50 ms and draws frames at least 16 ms apart (`src/terminal/frames.rs`). While `Notifications::busy()` is true, every tick redraws. On the desktop, notifications step twice per tick (`aura-desktop/src/shell/pacing.rs`).
- **Triggers:** about 60 call sites use `notifications.show(...)`, plus `UiCommand::ShowError`, `ShowSuccess` and `ShowWarning` from the session. One you can reproduce easily is typing an unknown slash command. `unknown_command` in `src/app/slash/mod.rs` posts the Warning "Unknown command: /foo. Type /help for available commands." That message is too long for the right panel, so it opens the band.
- **Not animated:** `src/alerts.rs` rings the terminal bell and can send a desktop notification (`notify-send` or `osascript`) when a long turn finishes. The INBOX tab shows an unread count. Neither one animates; the report will say so.

## How the capture works

The tests can already move the animation clock: `Notifications::rewind` and `settle` are `#[cfg(test)]`, and `renderer/tests/notifications.rs` uses `render_buffer` and `app_with_model`. So the capture is a scratch, `#[ignore]`d test inside the crate. It is deleted afterwards and never committed.

- Add `src/renderer/tests/notice_capture.rs` and a `mod notice_capture;` line in `src/renderer/tests/mod.rs`.
- The test builds `app_with_model(None)`, draws a few closed frames at 120x30 with `Theme::cyber()`, then submits `/foo` with `submit_message`, the same way a user would. If that message turns out not to open the band at this width, it falls back to a longer Warning through `notifications.show`.
- It uses a simulated clock with a 40 ms step (25 fps). Each frame calls `app.notifications.rewind(STEP)`, then `app.notifications.stage()`, then draws the full screen with `crate::render`. It goes on until the phase is back to closed, plus a few trailing frames. That is about 5 s, or around 125 frames. Each phase change restarts its own clock at the real `now`, so timing can drift by up to one step per phase. The report will mention this.
- For each frame it writes every cell's symbol and its fg and bg resolved to RGB to `/workspace/target/notice-capture/frames/NNN.txt`. `Reset` becomes the theme background or text colour, and named colours use the xterm palette. It also writes the phase and the elapsed milliseconds. `/workspace/target` is git-ignored.
- A small Python script, `/workspace/target/notice-capture/render.py`, uses PIL 10.2 (installed) with DejaVu Sans Mono, falling back to DejaVu Sans for missing glyphs. It draws each frame as a cell grid and saves `notice.gif` at 40 ms per frame. If time allows, ffmpeg (installed) also makes `notice.mp4`. It also saves a cropped GIF of just the right column and footer, so the motion is easy to see.
- Run it with `cd /workspace/repos/aura-harness && cargo test -p aura-ui-terminal --lib notice_capture -- --ignored --nocapture`, then `python3 /workspace/target/notice-capture/render.py`.
- Text frames for the report: crop the right column and footer at key moments. These are closed, border at about 40, 120 and 200 ms, words fading in at about 40, 80 and 160 ms, held, fading out, border halfway down, and closed again. The fade itself can't be seen in plain text, so its frames get the glyph colour's RGB as a note.

## Cleanup and what not to do

Nothing is shipped. COO2 said explicitly not to open a PR or queue anything, and that overrides the factory's usual `git_ship` step, so neither `git_start_task` nor `git_ship` is called. After the capture, delete `notice_capture.rs` and its `mod` line. Then check that `git status` shows the tree clean. The capture files stay under `/workspace/target/notice-capture/`.

## Steps to trigger it locally

The report will give these steps:

- Desktop: `cd repos/aura-harness && cargo run`. Terminal: `cargo run -- --terminal`. The window needs to be wide enough to show the right column (records or sandbox panel).
- Type `/foo` and press Enter. The sandbox panel's bottom border rises, "! Unknown command: /foo. Type /help for available commands." fades in, stays about 4 s, fades out, and the border drops.
- For an error (red `✗`, held 6 s) or several notices in a row, use any failing action, or post two notices quickly to see the queue keep the band open.
- Short footer notice: drag-select text in the chat to get "✓ Copied N characters".
- Bell and OS notification (not animated): `AURA_TUI_DESKTOP_NOTIFY=1 AURA_TUI_NOTIFY_AFTER_SECS=0 cargo run -- --terminal`, then finish a turn.

## Risks

- If the test build is slow, use the cached `/workspace/target`.
- If PIL can't draw a glyph, fall back to DejaVu Sans.
- If `/foo` fits on one footer line at 120 columns, use the longer fallback text and say so in the report.
