### The wheel leaves the hover alone; selecting past a panel's edge scrolls it

##### Fixed

- The wheel no longer moves the hover: while it scrolls a list under a
  still pointer, the hovered row, its underline and its tooltip stay on
  what they were on, until the pointer moves.

##### Added

- A selection dragged past the top or bottom of any panel's scrolling
  rows scrolls them under it, faster the further past the edge, and
  keeps extending: the chat and the terminal as before, and now the
  Record and side panels' lists and documents. It stops when the pointer
  comes back inside, the button is let go, or the rows can't scroll
  further.
