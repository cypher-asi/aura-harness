### The app's design tokens, motion and drawing reach zui

##### Added

- The UI can draw zui components (`repos/zui`): the desktop window paints
  a zui display list as its own quads, at its own sizes and in its
  palette (`aura_desktop::zui_paint`), and the terminal paints one into
  its cells in the theme's own colours (`aura_ui_widgets::zui_look`).
- `aura_ui::zui_look` gives zui the design system's sizes, the fold's
  motion and the app's icons by name.

##### Changed

- The fold's curve and its turn-round mid-flight run on zui's easing
  (`aura_ui::design::FOLD_MOTION`); every fold moves exactly as before.
