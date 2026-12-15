### Panel tabs swipe their accent border to the tab shown

##### Changed

- Panel tabs are one component, nested in each panel's header bar: the
  agents, chat, Kernel and side panels all draw their tabs, the shown and
  hovered looks and the accent border with it, in the terminal UI
  (`renderer::tabs::Tabs`) and in the desktop (`chrome::tabs::TabStrip`).
- Showing another tab, by a click or a key, swipes the accent border from
  the old tab to the new one in 150 ms, eased out: the old tab drains
  toward the new one as the new one fills from that side, with no gap
  and never both lit whole. A switch during a swipe goes on from where
  the border is. The desktop moves the border to the pixel; the terminal
  moves it a cell at a time. The time is one constant,
  `animation::TAB_SWIPE`.
