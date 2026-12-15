# IBM Carbon icons

The icons the AURA terminal UI and desktop app draw come from IBM's
Carbon Design System:

- Package: `@carbon/icons` 11.92.0
- Source: <https://github.com/carbon-design-system/carbon/tree/main/packages/icons>,
  fetched from <https://cdn.jsdelivr.net/npm/@carbon/icons@11.92.0/svg/32/>
- Copyright IBM Corp.
- License: Apache License 2.0, the full text in [`LICENSE`](LICENSE) next
  to this file, copied from the package.

## What we use

Only the SVG path data (the `d` attribute) of these 32-unit icons, kept as
strings in `src/icon/carbon.rs`:

`add`, `close`, `send`, `stop`, `edit`, `copy`, `folder`, `folder--open`,
`email`, `archive`, `tools`, `plug`, `screen`, `menu`, `maximize`,
`minimize`, `cloud`, `home`, `attachment`, `document`, `image`,
`settings`, `search`, `bot`, `password`, `power`, `user`, `subtract`,
`chevron--right`, `chevron--down`, `laptop`, `pause`, `play`,
`trash-can`, `checkmark`, `activity`, `arrow--up-right`, `branch`,
`flash`, `in-progress`, `checkmark--outline`, `misuse--outline`,
`pending`, `circle-dash`, `dot-mark`, `caret--right`, `arrow--left`,
`code` and `chip`.

## Changes (Apache-2.0 section 4(b))

The SVG files are not bundled. `scripts/gen_carbon_icons.mjs` keeps each
icon's path data, with runs of whitespace collapsed to one space, and
nothing else: the `<svg>` wrapper and its attributes are dropped, and a
`<circle>` becomes path data drawing the same circle as two arcs. A
`translate` of a hundredth of a unit or less on a path (`laptop` has one
of .005) is dropped, as it moves nothing at the sizes drawn. A
polygon path under a `rotate` (`code`'s slash) is kept as its points
turned by it, to three decimals. Other path data is unchanged. The `logo--*` icons, which show other
companies' trademarks, are not used.

To update, change `VERSION` or the list in the script and run
`node repos/aura-harness/scripts/gen_carbon_icons.mjs`.
