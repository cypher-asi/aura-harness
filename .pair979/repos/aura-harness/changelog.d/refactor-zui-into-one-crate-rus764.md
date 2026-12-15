### The UI takes zui as one crate

##### Changed

- `aura-ui`, `aura-ui-widgets`, `aura-ui-terminal` and `aura-desktop`
  depend on zui alone (`repos/zui`); the standard components they use
  are `zui::kit`. Nothing the app shows or does changes.
