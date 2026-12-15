### A sent message comes to the top of the chat, and the native chat keeps the grid chat's side padding and blank room below

##### Changed

- Sending a message scrolls the chat so the message sits at the top,
  even when the chat was scrolled up. The reply streams in below it and
  the view holds still. Once the reply reaches the blank room at the
  bottom (a quarter of the chat, as before), the chat follows the end
  with that room kept blank. This applies in the terminal chat and in
  the desktop window's native chat.
- The desktop window's native chat sets its text in the grid chat's
  column, with the same side padding, width limit and centering, so its
  lines wrap where the grid's do. A sent message's band reaches two
  cells past that column, as the grid's frame does, and a code block's
  text sits two cells into its box, as in the grid.

##### Fixed

- The native chat started a short chat at the bottom of the panel and
  kept its last line on the bottom edge. It now starts at the top, and
  keeps the bottom quarter blank under its last line, while a reply
  streams and after the window is resized.
- A thumbnail waiting in the ATTACHED strip was hidden: the chat took the
  strip's cells, so the thumbnail was cut away and the chat could show
  through. The strip now keeps its cells.
