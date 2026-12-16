### Attach images and files while editing a queued message

##### Changed

- Editing a queued message now takes attachments as composing a new one does: the attach button, Alt+A, paste and drop add images and files, numbered after the ones the message already has. The message's own `[image N]` and `[file N]` chips are real chips while you edit, shown in the ATTACHED strip; deleting one drops that attachment when you save. Before, attaching during an edit was refused. Works in the terminal UI and the desktop app.
