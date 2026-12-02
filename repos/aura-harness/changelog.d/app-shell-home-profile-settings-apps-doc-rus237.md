### Home, Profile and Settings apps, and a dock to switch between them

##### Added

- A dock at the bottom of the left column holds three apps: Home (the
  channels, projects, agents and chat, as before), Profile and Settings.
  Click a cell, press Alt+Shift+H, P or S, or type `/home`, `/profile`
  or `/settings [area]`; Esc in Profile or Settings goes back to Home.
  Home keeps the agent, the list and the chat it was on.
- Profile shows the signed-in name (or Guest), sign in and sign out, the
  account's details (what `/whoami` prints), the linked plans, the model,
  route and thinking level, and counts of projects, agents, channels,
  permanent and archived agents.
- Settings lists six areas, each a page of rows worked with the arrow
  keys, Enter and Space, or a click: Appearance (day or night mode, the
  main panel's border lines), Models (model, thinking, plan fallback),
  Permissions (work mode, approval level, policies), Notifications (bell,
  desktop notifications, how long a turn runs before it alerts), Account
  and Keyboard (the shortcuts). Notification changes last for the session.
- Settings' Appearance rows change the theming engine's day or night
  mode and panel borders, which the front end saves.
- `App::shell_app` and `App::dock_chrome` for front ends.

##### Changed

- The left panel's tabs (CHANNELS, PROJECTS, AGENTS, WORKFLOWS and the
  ARCHIVE, INTEGRATIONS and BENCH icons) are sections now, under a HOME
  title: one open at a time, the others folded to the standard list
  heading (`ListHeading`) with a
  chevron and a count. Headings above the open section stack at the top,
  the ones after it at the bottom, so each is one click away. Alt+1..7
  keep their numbers.
- The dock's icons come from the shared Carbon set (`aura_ui::icon`):
  `home`, `user` (added to the set here) and `settings`.

##### Removed

- The left panel's tab-bar leftovers: `AgentsTab::LABELLED`, `ICON_TABS`,
  `ICON_TAB`, `icon`, `icon_glyph` and `layout`, and the desktop's
  archive, plug and tools icons for agents-panel tabs.
