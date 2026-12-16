### The desktop paints POLICIES, HOST and a channel's INFO from what they show

##### Changed

- On the desktop, POLICIES, HOST and a channel's INFO are painted from
  what their info documents say rather than from the terminal UI's
  cells, pixel for pixel as before; what is drawn over them, such as
  the channel's menu, still comes from the cells. The terminal is
  unchanged.
- A side panel's view holds its list or its document in
  `aura_ui_terminal::view::PaneView::body` (a `view::BodyView`) instead
  of a list in `PaneView::list`, which now returns the list when there
  is one.

##### Added

- An info document keeps what it was asked to show, block by block
  (`aura_ui_widgets::components::InfoDoc`, `InfoBlock`,
  `Info::into_doc`, `Info::into_parts`), and lays out again into the
  same lines (`InfoDoc::lines`); `Info::buttons` sets out HOST's
  buttons, as many to a line as fit, and says where each is.
- A side panel's document on screen (`aura_ui_terminal::view::DocView`,
  `PaneView::document`).
