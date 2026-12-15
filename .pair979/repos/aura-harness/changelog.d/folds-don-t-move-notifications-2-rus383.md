### Folds don't move notifications

##### Fixed

- In the desktop app, folding or unfolding rows in a right panel no longer moves or cuts the notification showing under that panel. The fold motion now stops at the notice's raised border, and nothing moving is painted over it, so only the rows move. Keyboard and context-menu folds already switched at once and are unchanged.
- `App::notice_area` reports where the notice and its raised border were drawn in the last frame.
