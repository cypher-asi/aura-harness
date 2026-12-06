---
name: Paste in the TERMINAL tab
overview: 'Make every usual paste route reach the TERMINAL tab''s prompt in the desktop app and the terminal UI: keyboard chords, right-click Paste anywhere in the terminal, and middle-click of the primary selection. The desktop will also read the clipboard itself instead of relying only on external tools.'
created_at: 2026-12-05T22:30:49Z
author: 11cd67575759027f476d06dc44c77eafb341d53fe3b944e05ac51429ed859c93
model: claude/claude-opus-5-5
machine: aura-rus500-11cd
todos:
- id: branch
  content: git_start_task for terminal paste
  status: pending
- id: repro
  content: Write TUI and desktop repro tests for each paste route on the TERMINAL tab; confirm which fail on old code
  status: pending
- id: widgets
  content: 'aura-ui-widgets clipboard: Selection enum, read_selection with primary, pub read_image'
  status: pending
- id: tui-routes
  content: 'aura-ui-terminal: paste_routes module (keys, primary request, middle click), re-export clipboard'
  status: pending
- id: tui-menu
  content: Terminal text menu offers Paste; terminal prompt types image paths and refuses clipboard images
  status: pending
- id: tui-frontend
  content: crossterm front end reads primary on request; bracketed-paste unit test
  status: pending
- id: desktop
  content: 'aura-desktop shell/paste.rs: arboard-first reader, Shell::paste, paste_reader field, keys and refresh use it'
  status: pending
- id: checks
  content: fmt, clippy -D warnings, crate tests, check_file_size.sh
  status: pending
- id: ship
  content: changelog.d entry and git_ship
  status: pending
---

# Paste in the TERMINAL tab

Make every usual paste route reach the TERMINAL tab's prompt in the desktop app and the terminal UI: keyboard chords, right-click Paste anywhere in the terminal, and middle-click of the primary selection. The desktop will also read the clipboard itself instead of relying only on external tools.

## Todos

- [ ] git_start_task for terminal paste
- [ ] Write TUI and desktop repro tests for each paste route on the TERMINAL tab; confirm which fail on old code
- [ ] aura-ui-widgets clipboard: Selection enum, read_selection with primary, pub read_image
- [ ] aura-ui-terminal: paste_routes module (keys, primary request, middle click), re-export clipboard
- [ ] Terminal text menu offers Paste; terminal prompt types image paths and refuses clipboard images
- [ ] crossterm front end reads primary on request; bracketed-paste unit test
- [ ] aura-desktop shell/paste.rs: arboard-first reader, Shell::paste, paste_reader field, keys and refresh use it
- [ ] fmt, clippy -D warnings, crate tests, check_file_size.sh
- [ ] changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## What the TERMINAL tab actually is

The TERMINAL tab (`ChatTab::Terminal`, `App::terminal_mode`) is not a PTY. The prompt drawn inline in the chat panel (`renderer/chat_panel/terminal.rs`) is the app's own line editor, `App::input`. Enter sends the whole text as one `UiEvent::RunCommand`, and the command runs to completion with no stdin. The PTY in `aura-node/src/gateway/terminal_ws.rs` serves aura-os's web terminal and is not part of this tab. In both front ends a paste ends in `App::handle_paste` / `App::paste_clipboard` (`app/images/mod.rs`). The desktop (`aura-desktop/src/shell/keys.rs`, `refresh.rs`) calls `paste_from_clipboard`, which runs `xclip`/`wl-paste`/`pbpaste`/`powershell` through `aura_ui_widgets::clipboard::read`.

## Root cause, from reading the code

Each of these is a separate reason paste fails in the terminal:

- **Right-click Paste only works on the one prompt row.** A right click anywhere else in the terminal opens `TextTarget::Chat`, whose menu has only Copy (`context_menu/text.rs`, `text_items`). The desktop does the same through `open_chat_menu` in `shell/pointer/chat.rs`. In a terminal, right-click Paste works anywhere in the window.
- **Middle-click never pastes.** The desktop passes `Down(Middle)` to the TUI, and the TUI ignores it. In the crossterm front end, mouse capture swallows the middle click, so the host terminal never pastes either. Only Shift+middle-click gets through.
- **The desktop reads the clipboard only through external CLI tools, but copies with in-process `arboard`.** If xclip or wl-clipboard is not installed (the default on stock GNOME/Ubuntu), every desktop paste fails with "no clipboard tool found". This affects every route, the terminal's included.
- **In the crossterm front end, `is_paste_key` only matches `Char('v')`.** When the terminal reports Ctrl+Shift+V as a key (kitty protocol, or no binding in the emulator), it arrives as `Char('V')` with Shift. Shift+Insert passed through as a key is never recognised either.
- **At the terminal prompt, text is not always kept as text.** A pasted path to an image file is attached as an image, and an image on the clipboard is attached as a chip inside a shell command.

The build starts by writing the repro tests below. It confirms which of these fail on the old code before fixing anything, and the report states the confirmed causes.

## Decisions

- Ctrl+V pastes at the terminal prompt, as it does in VS Code's integrated terminal and Windows Terminal. There is no PTY, so Ctrl+V has no literal-next (`^V`) to keep. Ctrl+Shift+V, Shift+Insert and Cmd+V also paste.
- **Bracketed paste.** No shell reads keystrokes, so no shell can ask for bracketed paste and the app sends no markers. Pasted text always lands whole in the prompt: newlines are kept, CRLF and CR become LF, and nothing runs until Enter. That is the guarantee bracketed paste gives. The crossterm front end keeps asking the host terminal for bracketed paste (`\x1b[?2004h`), so a host paste arrives as one `Event::Paste`.
- Middle-click pastes the primary selection on Linux and the BSDs only. It pastes at the prompt's cursor, as terminals do, not at the click position. It works anywhere in the TERMINAL panel and on the input box. On macOS and Windows a middle click does nothing.
- Right-click anywhere in the TERMINAL panel offers Copy and Paste. Paste goes into the prompt. The CHAT tab's menu is unchanged.
- At the terminal prompt, a pasted image path is typed as text. An image on the clipboard shows a notice ("only text can be pasted at the terminal prompt") and attaches nothing.
- The desktop reads text with `arboard` first, and the primary selection with arboard's `GetExtLinux`/`LinuxClipboardKind::Primary`. The tool reader is the fallback. Images are still read with the tools first, since arboard is built without `image-data`. No new dependency.

All of this goes in the module doc of a new `app/paste_routes.rs` in aura-ui-terminal, and the desktop side in a new `shell/paste.rs`.

## Changes

**aura-ui-widgets** (`src/clipboard/mod.rs`, 370 lines):
- Add `pub enum Selection { Clipboard, Primary }`.
- Add `pub fn read_selection(Selection)`. For `Primary` it tries `wl-paste --primary --no-newline`, then `xclip -selection primary -o`. On macOS and Windows `Primary` returns `Clipboard::Empty`.
- Make `read_image` public.
- `read()` becomes `read_selection(Selection::Clipboard)`. If the file goes past 500 lines, move the readers into `clipboard/read.rs`.

**aura-ui-terminal:**
- `lib.rs`: re-export `clipboard` publicly, so the desktop can name `Clipboard` and `Selection`.
- New module `app/paste_routes.rs` holds the routes:
  - `is_paste_key`, moved from `keys/mod.rs`. It now matches `v` or `V` with Ctrl or Super, and Shift+Insert.
  - `request_primary_paste` and `pub fn take_primary_paste_request`. They use a new `primary_paste_requested` flag in `input_state.rs`, so `take_paste_request` keeps its signature and existing tests stay as they are.
  - `middle_click_paste(mouse)`. It is hooked into the existing `||` chain in `mouse_on_chrome`, which costs one line because `mouse.rs` is at 498 lines.
- `context_menu/text.rs`: `TextTarget::Chat` offers Paste when `terminal_pane()` is true, enabled by the clipboard peek. `run_text_item` maps `(Chat, Paste)` to `request_paste`.
- `images/mod.rs`:
  - `handle_paste` skips `pasted_image_path` in terminal mode.
  - `paste_clipboard` becomes `pub` and refuses `Clipboard::Image` in terminal mode with the notice.
- `terminal/mod.rs` `before_frame`: also takes the primary request and calls `read_selection(Selection::Primary)`.
- `app/mod.rs`: add `mod paste_routes;` (497 lines now, stays under 500).

**aura-desktop:**
- New `shell/paste.rs`:
  - `pub type Reader = fn(Selection) -> io::Result<Clipboard>`.
  - `system_read`, which uses arboard first with the tools as fallback.
  - `Shell::paste(selection)`.
  - `take_pastes(tui, reader)`.
- `shell/mod.rs`: a `paste_reader: paste::Reader` field on `Shell`, set to `system_read` (484 lines now, about 3 more).
- `keys.rs`: the Shift+Insert and chord paste lines call `self.paste(Selection::Clipboard)`. The line count stays the same, which matters at 497 lines.
- `refresh.rs` `render_front`: calls `take_pastes` with the reader, so Ctrl+V, the menu's Paste and middle-click all read through it.

## Tests (they fail on the old code)

TUI: new `renderer/tests/terminal_paste.rs`, registered in `renderer/tests/mod.rs`. The tests use the existing helpers `app_with_model`, `type_text`, `render_buffer` and `mouse_at`.
- A table of keys at the TERMINAL prompt, each of which must request a paste: Ctrl+V, Ctrl+Shift+V (as `V` with Shift), Cmd+V and Shift+Insert.
- A right click on a row of terminal output offers Paste, and picking it requests a paste.
- A middle click on the output requests a primary paste (`cfg` Linux).
- A multi-line paste with CRLF lands intact as LF, and sends no `RunCommand`.
- A pasted path to an existing PNG in a tempdir is typed, not attached.
- A clipboard image at the prompt attaches nothing and shows the notice.
- A focused list search taken away by a click does not take the terminal's paste.
- A `keyboard.rs` unit test: `enable_bracketed_paste` writes `\x1b[?2004h`.

Desktop: new `shell/tests/paste.rs`, registered in `shell/tests/mod.rs`. The stage is on a member's TERMINAL tab (`select_pane_tab(PaneTab::Chat(ChatTab::Terminal))`), with `paste_reader` set to a fake that answers different text for `Clipboard` and `Primary`.
- Ctrl+V, Ctrl+Shift+V, Shift+Insert and Super+V each put the clipboard text in `tui.input()`.
- Multi-line text arrives intact and nothing runs.
- Right-click on the terminal output, then Paste, inserts the text.
- A middle click inserts the primary text (`cfg` Linux).
- A clipboard image in the terminal attaches nothing.

## Shipping

- Call `git_start_task("terminal paste")`.
- Run, from `repos/aura-harness`:
  - `cargo fmt`
  - `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
  - `bash scripts/check_file_size.sh`
- No dependency changes, so no hakari run is needed.
- Add `repos/aura-harness/changelog.d/<branch-suffix>.md`, then call `git_ship`.
- Other members are editing `crates/ui` and the desktop shell at the same time. Keep edits to the paste lines and resolve any conflicts the queue reports.
