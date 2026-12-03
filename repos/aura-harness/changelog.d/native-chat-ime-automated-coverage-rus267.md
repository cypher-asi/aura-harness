### Typing through an input method in the desktop's native chat is sturdier

##### Fixed

- A composition left open, for example by switching windows on X11,
  no longer swallows every key that follows.
- Text composed and committed right after a key that typed the same
  text is no longer dropped.
- The caret and the input method's candidate window stay inside the
  input box for a long composition, and at the composition's end when
  the input method puts its caret past it.
- On X11 the candidate window opens under the line being typed instead
  of over it.
- Text being composed shows without waiting behind a streaming reply.

##### Added

- `docs/desktop-native-chat-ime-checklist.md`: a short manual check
  for input methods on Windows, Wayland and X11.
