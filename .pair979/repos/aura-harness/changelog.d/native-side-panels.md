### The desktop draws MEMBERS and TRACE from what they show

##### Added

- The terminal UI hands a side panel's list over as what it shows: each
  item's icon, name, detail, time or step number, and whether it is
  highlighted or shaded (`aura_ui_terminal::view`, `App::set_host_panels`,
  `App::pane_views`). The terminal draws the same view through the list
  widgets, so its screens are unchanged.
- The desktop paints MEMBERS and TRACE from those views instead of from
  the grid's cells, pixel for pixel as before; the grid still holds the
  lists for the pointer and text selection, and a menu or notice over
  them still comes from the grid. `AURA_DESKTOP_NATIVE_PANELS=0` paints
  them from the grid.
- Desktop screens of MEMBERS and TRACE (hovered, a member's process
  shown over the chat, scrolled, under a notice, a narrow window)
  painted both ways and compared pixel for pixel, saved with a picture of the difference when they differ, and a
  benchmark of a full TRACE scrolled and growing, drawn both ways
  (`side_panel_timings`).
