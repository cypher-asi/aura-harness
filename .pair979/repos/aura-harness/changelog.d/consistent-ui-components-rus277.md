### One set of UI components: headings, icons, buttons, a copy button, one fold

##### Added

- A design system: the sizes, spacing, colors and motion every panel
  uses live in one place (`aura_ui::design`, `aura_ui_widgets::design`),
  with an icon and a button component in two sizes each and a standard
  copy button, labelled (`Copy`) or icon only. See
  `docs/design-system.md`.
- Channel INFO's CHANNEL heading has a copy button for the `#slug`, and
  PROJECT one for the project's folder. A click copies and shows a check
  at once, which reverts after two seconds, and the heading under it
  does not fold.

##### Changed

- Every heading's label is the secondary gray, in capitals at the items'
  size, and starts where item names start; plain headings (the vault's)
  line up with foldable ones.
- The LOG tab's copy button reads `Copy` and says `Copied` as soon as it
  is clicked.
- No blank row after a section's content: channel INFO's sections and
  CHANNELS' groups follow each other directly.
