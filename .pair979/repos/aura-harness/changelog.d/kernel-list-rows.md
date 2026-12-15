### KERNEL's records get the lists' room on the desktop

##### Changed

- On the desktop, KERNEL's records are drawn 1.5 rows tall, as every
  other single-line list of the side and Kernel panels is, so the same
  room is between them and fewer show at once; the desktop paints them
  from what they show, pixel for pixel as from the grid. The terminal
  is unchanged.

##### Added

- A list's view can hold a kernel record in KERNEL's columns
  (`aura_ui_terminal::view::ListRow::Record`, `view::RecordRow`).
