### A sent message comes to the top of the chat, with a blank bottom third and the native chat's side padding

##### Changed

- Sending a message scrolls the chat so the message sits at the top,
  even when the chat was scrolled up. The reply streams in below it and
  the view holds still. Once the reply reaches the blank bottom third,
  the chat follows the end with that third kept blank. This applies in
  the terminal chat and in the desktop window's native chat.
- The blank space kept under the end of the chat is now the bottom third
  of the chat, not a quarter, in both chats.
- The desktop window's native chat sets its text in the same column as
  the terminal chat, with the same side padding, width limit and
  centering, so its lines wrap where the grid's do. A sent message's band
  reaches two cells past that column, as the grid's frame does.

##### Fixed

- The native chat started a short chat at the bottom of the panel and
  kept its last line on the bottom edge. It now starts at the top, and
  the last line stops above the blank bottom third.
- A thumbnail waiting in the ATTACHED strip was hidden: the chat took the
  strip's cells, so the thumbnail was cut away and the chat could show
  through. The strip now keeps its cells.
