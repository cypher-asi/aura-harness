### Right panel info views use the standard header and row height

##### Changed

- On the desktop, a channel's INFO, HOST, POLICIES and an empty QUEUE's
  note paint their section headers and lines as single-line list rows,
  as tall as every other panel's headers and items (CHANNELS, MEMBERS,
  TRACE). They were painted at the grid's own row height, about two
  thirds of a list row. Their padding and type size were already the
  lists'; a terminal is unchanged.
- REPO's filter strip is the one band left at the grid's row height
  (`App::flat_band`, formerly `App::document_band`).

##### Added

- Tests: INFO's band at the desktop pitch is single-line rows with its
  headings marked; INFO, HOST and POLICIES bands are list rows; on the
  window's pixels INFO's rows are CHANNELS' height and its chevrons and
  agent dot sit in the shared icon column.
