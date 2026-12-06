### Cell restyling through zui

##### Changed

- A lit button, a hovered slot, a link's underline, a selection and a
  jump's flash restyle their cells through `zui_look::cell_lines::ground`
  rather than calling the buffer's `set_style`, and the `zui_only` test
  now treats a buffer's `set_style` as painting outside zui.
