### A + button in the chat input attaches files

##### Added

- The chat prompt's first column is now a `+`: clicking it, pressing
  Alt+A or typing `/attach` asks for a path on the input line (Enter
  attaches, Esc gives the draft back); `/attach <path>` attaches at once.
  This works the same in the terminal and the desktop app. In the desktop
  app, dropping a file on the window attaches it (a folder still starts a
  project).
- Each file gets a `[file N]` chip, as images get `[image N]`. The
  ATTACHED strip above the input lists images as thumbnails and files as
  `[file 1] report.pdf · 120 KB`, each with a `✕` that takes it off. A
  sent or reloaded message shows its files as chips under its text.
  Limits are checked as you attach, with the file and the limit named.
