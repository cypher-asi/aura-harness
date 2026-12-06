### Integrations: edit an integration's details in the main panel

##### Added

- A left click on an integration in INTEGRATIONS opens its page in the
  main panel, in the terminal and in the desktop window. The page shows
  its facts (status, what it is and provides, how it signs in, access,
  tools, whether a key is stored), a field for each setting, its key or
  login, "Test connection" and "Disconnect", then Cancel and Save. It is
  built on zui-kit's new `FormPanel` component.
- Save sends one `IntegrationAction::Save` with only what changed. It
  sets each changed setting in order, then checks and stores a key or
  login that was typed, and stops at the first refusal. The settings
  persist in `config.json`. The status line says "Saving…" until the
  answer comes back: the form then reloads clean, or keeps the edits and
  shows the error.
- Each setting is checked as the engine checks it (URL, number and its
  bounds, whole number, true/false, one of its choices) and the error
  shows under the field. `IntegrationFieldView` now carries the
  setting's `kind`.
- Cancel, or Esc after a change, puts the stored values back. Esc with
  nothing changed closes the page. The main panel says to pick an
  integration, "No integrations." or "Loading…" when there is nothing to
  show.

##### Changed

- A right click on an integration opens its menu. A left click used to.

##### Security

- The stored key never reaches the UI. A typed key or password shows as
  dots, and neither copy nor cut takes it, in the page or in a dialog.
  `Debug` of a Save hides it.
