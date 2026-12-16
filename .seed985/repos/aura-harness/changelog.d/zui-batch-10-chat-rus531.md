### The chat draws through zui

##### Changed

- The chat, in the terminal and in the desktop's native chat, draws
  through zui: its rows, prose, avatars, copy buttons, links, the input
  box, the channel welcome, selections, attachments, the caret and
  notices. They look as before.
- The check that nothing paints outside zui now reads past a test
  module's declaration and finds ratatui widgets drawn with `render`.

##### Removed

- The unused `ToolCard` and `InputField` widgets.
