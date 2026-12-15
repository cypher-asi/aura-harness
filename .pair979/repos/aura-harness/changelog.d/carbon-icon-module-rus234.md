### Icons from IBM Carbon

##### Added

- One icon module for every front end: `aura_ui::icon::Icon`, with IBM
  Carbon's outlines (`@carbon/icons` 11.92.0, Apache-2.0; the license
  and what we took are in `crates/ui/aura-ui/assets/carbon/`). The
  terminal shows each icon's Unicode glyph as before; the desktop app
  (`App::set_host_icons`) fills Carbon's outline, two cells wide and
  nudged onto whole pixels. See `docs/icon-shortlist.md`.
- `scripts/gen_carbon_icons.mjs` regenerates the outlines, about 5.5 KB
  of path data, from the pinned package.
