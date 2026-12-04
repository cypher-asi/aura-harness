### Selected text reads in the accent

##### Fixed

- Selected text in the desktop app no longer shows as a solid white
  block in the side panels (INFO, MEMBERS, TRACE and the rest): the grid
  no longer marks the blank rows a hosted panel leaves for the window to
  paint, and the window draws the selection on the panel's own text.
- Selected text everywhere (chat messages, side panels, the input box,
  dialog fields, a heading being renamed, search fields and the
  terminal UI) is drawn on the theme's accent with black text, instead
  of reverse video, the slate row fill or a faint accent tint.

##### Added

- A theme token for the ink on selected text, `on_text_selection`
  (`JET`, `#000000`, in every theme), and
  `ThemeColors::text_selection()`, which gives the accent fill and that
  ink. `components::select_cell` marks a grid cell as selected text, and
  `Selection::cells` lists the cells of a selection in view.
