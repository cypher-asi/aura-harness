### Folding a list on the desktop keeps its rows where they are painted

##### Fixed

- On the desktop, a list opening or closing under its chevron places
  and cuts its rows where the list paints them, reaching into the
  panel's border and sharing the panel's height. Before, it used the
  old row layout, so the first frame of a fold cut the top of the row
  closing, such as an agent's tree line.
- `main` passes fmt, Clippy with warnings denied, the tests and the
  file-size check again: two desktop pointer tests aimed at rows by
  the old row layout and now ask the painter where a row is; dead
  `name_style` and the no-op `pad_top` are gone; long functions and
  `pointer/tests/lists.rs` are split.
