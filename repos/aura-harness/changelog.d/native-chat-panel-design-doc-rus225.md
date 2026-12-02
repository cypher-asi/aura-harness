### A plan for drawing the desktop's chat panel natively

##### Added

- `docs/desktop-native-chat.md`, a design doc for moving the desktop
  app's main chat panel off the terminal's cell grid and onto the
  window's own wgpu drawing, as the side panels were: how the chat is
  drawn today, what the native panels already give it, a shared chat
  model with the terminal keeping its own renderer, eleven phases behind
  `AURA_DESKTOP_NATIVE_CHAT`, and the decisions left to the user. No
  behavior changes yet.
