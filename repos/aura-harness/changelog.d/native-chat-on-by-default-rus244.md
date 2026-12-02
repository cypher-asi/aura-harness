### The desktop draws its chat natively by default

##### Changed

- The desktop's chat is now drawn natively by default: text in pixels,
  selection and copy, the input box with input methods, thumbnails.
  `AURA_DESKTOP_NATIVE_CHAT=0` brings back the grid's chat for this
  release.

##### Fixed

- In the native chat, the columns beside the chat's scrollbar drag it
  again instead of starting a text selection.
