### The chat input's + attaches files again

##### Fixed

- Clicking the `+` at the left of the chat input on the desktop now opens
  the system's file picker; before, nothing happened. The picker ran
  rfd's blocking dialog on a plain thread, and zbus, built with tokio as
  its only runtime, panicked there without a runtime, so the picker died
  silently. It now awaits rfd's async dialog on a tokio runtime of the
  picker's own that lasts for the whole process, because ashpd keeps its
  D-Bus connection open for good. Alt+A and a bare `/attach` open the
  picker again too.
- A picker that fails or panics now says why in a warning and asks for
  the file's path on the input line (`Attach file: `), as the terminal
  does, instead of doing nothing.

##### Changed

- The attach button is IBM Carbon's `add` (`Icon::Add`) on the desktop
  instead of the `attachment` paperclip, and `+` in a terminal as
  before. It takes two cells, the icon's and the blank cell the icon
  spills into, so the whole drawn `+` lights with `surface_hover` and
  takes the click.
