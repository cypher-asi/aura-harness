# Native chat IME: manual checklist

The desktop draws its chat input itself (decision 20 of
[`desktop-native-chat.md`](desktop-native-chat.md)), and the grid's
chat, which took plain keys only, is gone (decision 25): an input
method has nothing else to fall back to. So typing through one has to
be checked on real machines. Everything that can be
checked without a real input method is covered by tests (see the end of
this page). This page covers what is left: the system's input method,
its candidate window and the window manager. Each platform takes about
five minutes.

## Before you start

- Build or install the desktop and open a chat with any agent. The
  input is drawn natively in every chat state, a conversation on
  screen or not, and on the TERMINAL tab (decision 26).
- Set up one Japanese input method (and Korean on Windows if you can),
  as listed under each platform.
- "Composing" below means the underlined text the input method shows
  before you confirm it. The desktop draws it shaded, like a chip, at
  the caret.

## Every platform

Do these on each platform. The platform sections add what is specific
to it.

1. **Compose and commit.** Switch to Japanese and type `nihon`.
   - Composing shows at the caret, shaded, and grows as you type: each
     key replaces it, it is never added on a second time.
   - The candidate window opens next to the caret, not at the window's
     corner or the screen's.
   - Press Space to convert, then Enter to confirm. `日本` is typed once,
     the caret is after it, and **no message is sent**.
2. **Enter while composing doesn't send.** Type `hello `, then compose
   `nihon` and press Enter to confirm. Only the conversion is
   confirmed. Press Enter again: `hello 日本` is sent.
3. **Commit in the middle.** Type `ab`, press Left, compose and confirm
   `nihon`. You get `a日本b` (or `aにほんb` if you didn't convert), and
   `aにほんb` showed while you were composing.
4. **Cancel.** Type `hi`, compose `niho`, press Esc (twice with some
   input methods). The input reads `hi` with no shading left, and the
   next plain key types normally.
5. **Keys while composing.** Type `hi`, compose `nihon`, then press
   Backspace, Left, Right, Up and Down. They edit the text being
   composed or move through candidates. They never edit `hi`, and Up
   doesn't bring back an earlier message.
6. **Switch away while composing.** Compose `niho`, Alt+Tab (or click)
   to another window, then come back. Typing plain letters (after
   switching the input method to English if needed) types them. Keys
   must not be swallowed.
7. **Wrapping.** Compose and confirm `nihongo` enough times to fill more
   than one row of the box. Rows wrap inside the box, the caret ends on
   the last row, and the candidate window follows the caret down to it.
   Ctrl+Up takes the caret to the start: compose there, and the
   candidate window is at the first row.
8. **Resize and scale.** Make the window narrower and wider, and set the
   display to 150% (or 200%) scaling if you can. Compose again: the
   candidate window still opens at the caret.
9. **A long composition.** Fill most of a row with confirmed text, then
   compose `nihongo` six times without confirming. The composition
   wraps onto rows of its own inside the box, shaded, the box grows to
   hold it, and the caret and the candidate window follow it to its
   last row. Escape gives the rows back. Report any text past the box's
   right edge.
10. **The first message.** Create a new agent (or open one whose chat
    has no messages), then open an empty channel, then the TERMINAL
    tab. In each, before anything else is in the chat, compose and
    confirm `nihon`: composing shows at the caret, shaded, and the
    candidate window opens next to it. Press Enter: `日本` is sent (on
    TERMINAL it runs as a command). Do it once while a chat you just
    switched to is still loading, too.
11. **Notes.** Open Notes (Alt+Shift+N), open a note and click in its
    text. Compose and confirm `nihon` in the middle of a line: the
    composition shows inside the line, underlined, the rest of the line
    moving right and wrapping with it, and the candidate window opens
    under the caret. `日本` is typed once and the title says `editing`.
    Esc cancels a composition without leaving the note. With a German
    or US-International layout, press `´` then `e`: `´` shows composed,
    then `é` is typed. Do the same in the search row (`/`) and in a
    rename (`r`): the composition shows before the bar.

## Windows

Use Microsoft IME for Japanese (Settings > Time & language > Language),
and Microsoft Korean IME if you can.

- Run "Every platform" steps 1 to 10.
- **Korean.** Type `gksrmf` (한글). Each syllable is shown at the caret
  while you type and is confirmed as the next one starts. You get
  `한글`, each syllable once.
- The candidate window sits below the line you're typing on, or above
  it near the bottom of the screen. It must not cover the composing
  text.

## Wayland (GNOME and KDE)

Use IBus with Mozc (`ibus-mozc`) on GNOME, or fcitx5 with Mozc
(`fcitx5-mozc`) on KDE. Check that the desktop runs as a Wayland window
(`echo $XDG_SESSION_TYPE` reads `wayland`, and `WAYLAND_DISPLAY` is
set when it starts).

- Run "Every platform" steps 1 to 10.
- With fcitx5 on KDE, the candidate window should follow the caret. Some
  compositors put it at the window's corner whatever the app asks.
  Report it with the compositor's name and version if so.
- Step 6 matters most here: switch away using the keyboard and using
  the mouse.

## X11

Use IBus or fcitx5 with Mozc under an X11 session (`echo
$XDG_SESSION_TYPE` reads `x11`), or force X11 under Wayland with
`WAYLAND_DISPLAY= aura-desktop`. Check that `XMODIFIERS` is set
(`@im=ibus` or `@im=fcitx`).

- Run "Every platform" steps 1 to 10.
- **The candidate window must not cover the line being composed.** X11
  takes only a point for the candidate window, and the desktop gives it
  the caret's bottom, so the list should open just under the line.
- Step 6 matters most here: X11 may not say a composition ended when
  the window loses the keyboard. The desktop drops it itself.

## What to report

For each platform, say which of steps 1 to 10 passed, plus the platform's
own checks. Name the input method and its version. Name the compositor
too on Wayland. For a failure, say what you typed, what showed and what
you expected, with a screenshot of the candidate window if it's in the
wrong place. If typing is blocked, say so first: there is no other
chat input to fall back to.

## What the tests already cover

The tests in `crates/surface/aura-desktop/src/shell/window/ime/tests/`
feed winit's IME events through the shell in the order each platform
sends them:

- A Japanese composition in Windows' order, with several preedits, a
  conversion and a commit. Each update replaces the last, and the text
  is typed once.
- A commit in the middle of text, a cancel with Esc, and a Korean
  commit followed at once by the next syllable (Wayland's order).
- Enter, Backspace, Delete, the arrows, Home, End and Tab while
  composing: nothing is sent or edited.
- A composition is dropped when the window loses the keyboard, when the
  input method is switched on again, or when the input box goes.
- A commit of a key's own echo is skipped, but a composed commit of the
  same text is typed.
- A hundred and twenty CJK characters wrap, with the caret on the last
  row, and Backspace and Left work after them.
- The IME area follows the caret: as text is typed, at the preedit's
  caret, kept within the preedit and the box, on a wrapped row, after
  Ctrl+Up scrolls the box, and after a resize and at 2x scale.
- What the window tells the system: IME is allowed only while the input
  is drawn natively, the area is sent again only when it moved, and X11
  is given the caret's bottom.
- The frame that shows a preedit goes before the session's commands
  waiting (`shell/window/tests.rs`).
- The first message, composed, committed once and sent in a chat with
  no messages, one loading and an empty channel's welcome; the
  TERMINAL tab's prompt composing; a cancel in an empty chat; and no
  caret left for the input method once the input is no longer native
  (`states.rs`, decision 26 of
  [`desktop-native-chat.md`](desktop-native-chat.md)).

The tests can't check the system's own part: that its candidate window
goes where it's told, and that the window manager hands the keyboard
over as expected.
