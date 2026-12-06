### zui batch 11 landed

##### Changed

- The zui close-out (batch 11) lands on main, merged with the menus
  and dialogs (batch 8, q1272) and with what main added since: Send
  Now in the content face, the member card's title, SWARM's graph and
  the terminal's typed text, each on the cell runs.
- A lit button, a hovered slot, a link's underline, a selection and a
  jump's flash restyle their cells through `zui_look::cell_lines::ground`
  rather than calling the buffer's `set_style`, and the `zui_only` test
  now treats a buffer's `set_style` as painting outside zui.
