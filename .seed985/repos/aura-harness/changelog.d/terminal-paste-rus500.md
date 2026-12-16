### Fixed

- Paste works in a member's TERMINAL tab by every usual route. Ctrl+V, Ctrl+Shift+V, Cmd+V and Shift+Insert paste. A right click anywhere in the terminal offers Paste. On Linux, a middle click pastes the primary selection. Multi-line text lands whole at the prompt and runs only on Enter. At the terminal prompt, an image path is typed as text and an image on the clipboard is refused with a notice.
- The desktop app reads the clipboard with the same library it copies with, so pasting no longer needs `xclip` or `wl-clipboard` installed. The clipboard tools are now only the fallback.
