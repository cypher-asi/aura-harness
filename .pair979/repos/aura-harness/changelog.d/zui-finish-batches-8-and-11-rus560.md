### Menus and dialogs drawn through zui

##### Changed

- The right-click menu, the dropdown, the power menu, every dialog, the
  `/` and `@` menus, the CONTEXT panel and the image viewer draw through
  zui's cell bridge, and the desktop's menu card through zui's display
  list boxes. They look and behave as before; cell goldens of every
  menu and dialog open, and pixel goldens of the desktop's menu card,
  were recorded first and pass after.
- `components::popup_block` is now `draw_popup_menu`, which draws the
  `/` and `@` menus' box with its lines.
