### The TERMINAL tab is a real terminal

##### Changed

- Each chat's TERMINAL tab on this computer now runs your own shell, interactive, on a pseudo-terminal, emulated as xterm (alacritty_terminal, in the new `aura-exec-pty` crate) and drawn cell by cell in the desktop window and the terminal UI. vim and nvim, less, man, htop, git's pager, `clear`, tab completion, job control and Ctrl-C/Ctrl-D/Ctrl-Z/Ctrl-L work; before, each line ran in a new `sh -c` with its input closed and only its text output was shown, so none of them did. Keys, pastes (bracketed when asked), the pointer and the panel's size go straight to the shell; Ctrl+` goes back to CHAT. A key's echo shows in the same frame (0.3 ms median in a debug build); heavy output is parsed off the UI thread and drawn at most once a frame; `cd` shows with the shell's own prompt, and the folder is kept through OSC 7. A cloud agent's tab still runs a line at a time. See `docs/terminal.md`.
