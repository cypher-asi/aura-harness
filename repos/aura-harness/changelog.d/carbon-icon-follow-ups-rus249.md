### Carbon icon follow-ups

##### Added

- `Icon::FoldClosed`, `Icon::FoldOpen` and `Icon::Submenu`, IBM Carbon's
  `chevron--right` and `chevron--down` (U+10F01C to U+10F01E, appended so
  no codepoint moves). Their terminal glyphs are `▸`, `▾` and `›`, as
  before.
- A terminal can show Carbon's icons when its font has them: Settings ›
  Appearance › Icons › Carbon icon font, the appearance's `icon_font`
  (`App::set_icon_font`), kept in `appearance.json`. Off by default, so a
  terminal shows the plain glyphs it always has; the desktop draws the
  icons itself and has no such row.

##### Changed

- The shared list heading's fold chevron (`ListHeading`, under MEMBERS,
  ARCHIVED, INFO, TASKS, CHANNELS' groups, the agents panel's sections
  and every day heading) and the menu's submenu mark are those icons: on
  the desktop Carbon's chevrons in the cells `▸`, `▾` and `›` take, in a
  terminal the same glyphs. Lists pick the icons up in `Body::draw_rows`
  (`ListView::with_icons`); `menu_lines` and `render_menu` take
  `(selected, icons)`.
- On the desktop, a hovered agent row's archive button is Carbon's
  outline `archive` icon in the `✕` cell (`AgentButton::drawn`, with
  `tree_row` taking `(buttons, icons)`); its hit area is unchanged.
- The desktop turns a Carbon heading chevron on a click as it turns the
  sketched one, over the same 150 ms: Carbon's right chevron turned part
  way (`shapes::chevron_in`, from U+10FD00), starting and ending on the
  two fold icons.

##### Removed

- `CHEVRON_OPEN`, `CHEVRON_FOLDED` and `SUBMENU_MARK`, in favour of the
  icons; `shapes::chevron`, in favour of `shapes::chevron_in`.
