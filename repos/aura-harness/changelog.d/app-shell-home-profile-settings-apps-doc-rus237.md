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
- `App::shell_app`, `App::dock_chrome` and `App::appearance` /
  `App::set_appearance` for front ends and the theming engine.
