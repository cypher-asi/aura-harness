### Carbon icons in the side panels

##### Changed

- The side panels draw their icons from `aura_ui::icon::Icon`: the `+`
  of New agent, channel, workflow, bench and project, the project
  folders and a project row's `+`, and the cloud and home marks of the
  agent rows, members and the footer switch. The desktop app fills them
  with IBM Carbon's outlines; the terminal shows the same glyphs as
  before.
- The terminal's own title bars, side tabs, hamburger and agent archive
  button take their glyphs from the icon module too.
  `AgentsTab::icon` and `SidePanelTab::icon` now return an `Icon`, and
  `icon_glyph` gives the text the terminal draws.

##### Removed

- The desktop's hand-drawn folder and cloud shapes, replaced by Carbon's
  `folder`, `folder--open` and `cloud`.
