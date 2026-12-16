### Backspace at an empty terminal prompt stays in the terminal

##### Fixed

- Backspace with nothing typed at the TERMINAL prompt no longer switches the chat panel back to CHAT, in the terminal UI and the desktop app, in an agent's, a channel's or a member's chat. It deletes before the cursor as a terminal does, and does nothing on an empty line. Esc, Shift+Left/Right and the tab headers still switch; `$` on an empty CHAT line still opens TERMINAL.
