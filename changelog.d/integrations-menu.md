### Integrations: one row each, actions in a menu, and keys paste in

##### Changed

- INTEGRATIONS draws each integration on one row: its status dot, icon
  and name. The description, status, last result, what it provides and
  the actions under the selected row are gone.
- An integration's actions are in a menu, as a project's or an agent's
  are: Enter, a click or a right click on its row opens it, with
  Connect…, Settings, Test and Disconnect where they apply. Settings
  opens a submenu of the integration's settings and their current
  values; picking one asks for its value. The letter keys `c`, `e`, `t`
  and `d` no longer run actions, and a setting is no longer typed as
  `key=value`.
- What an action said shows once as a notice, an error when it failed,
  instead of under the row.

##### Fixed

- Ctrl+V, or a right click in the input box, pastes into a prompt: an
  integration's key or setting, or a sign-in's email, password or code.
  Before, both did nothing there and only the terminal's own paste
  worked. An image on the clipboard is refused there with a notice.
