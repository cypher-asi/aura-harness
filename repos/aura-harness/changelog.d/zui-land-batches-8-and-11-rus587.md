### zui batches 8 and 11 landed

##### Changed

- The zui close-out (batch 11) lands on main, merged with the menus
  and dialogs (batch 8, q1272), Send Now in the content face, the member
  card's title and SWARM's graph.
- Send Now's words take the content face through the new public
  `components::in_content_face`, as the cell marks are private now; the
  desktop reads them as a content run. SWARM's slot dots are marked for
  centring through the new public `StatusIcon::mark`.
- A lit button, a hovered slot, a link's underline, a selection and a
  jump's flash restyle their cells through `zui_look::cell_lines::ground`
  rather than calling the buffer's `set_style`, and the `zui_only` test
  now treats a buffer's `set_style` as painting outside zui.
