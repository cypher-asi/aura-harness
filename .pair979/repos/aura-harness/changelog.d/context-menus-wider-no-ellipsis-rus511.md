### Right-click menus are wider and read whole

##### Changed

- Every right-click menu and dropdown, in the terminal UI and the
  desktop app, is a roomier card: 2 columns of blank each side of the
  words, at least 4 columns before a submenu's `›`, and at least 24
  columns inside the frame. The values live in
  `components::menu::look` (`PAD`, `MARK_GAP`, `MIN_WIDTH`) and the
  style guide.
- Menu labels no longer end in `…` (`Edit channel`, `Archive channel`,
  `Remove project`, `Connect`, `Rename`, `Delete`, `Force quit` and the
  rest). In a menu, `…` now only means a label was cut because the
  window is too narrow: the menu first tightens its spacing, then cuts,
  and still stays on screen.

##### Fixed

- A button a menu covers in a terminal no longer keeps its hover mark in
  the frame recorded under the menu.
