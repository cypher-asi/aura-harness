### Desktop: right-click menus open at the pointer

##### Fixed

- In the desktop app a right-click menu opened far from the pointer in
  the left panel and every other list drawn taller than its cells (the
  "New group" menu low in CHANNELS showed mid-panel). The menu was
  anchored at the list row under the pointer but painted on the plain
  grid, where that row sits higher. The desktop now tells the terminal
  UI where the pointer is painted (`App::set_pointer_painted_at`), and a
  menu a click opens is anchored there; the chat's menus too.
- Where the desktop paints a menu as a card taller than its cells,
  whether it fits below the pointer, and where it goes above it, now go
  by the card's rows (`place_hosted_menu`), so near the window's bottom
  it ends above the pointer and stays whole.
