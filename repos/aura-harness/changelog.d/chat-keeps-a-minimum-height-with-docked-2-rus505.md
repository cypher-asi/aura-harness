### The chat keeps its rows with the to-do drawer or queue open

##### Fixed

- On a short terminal (below about 20 rows) or in a small desktop window
  (such as 900x330), opening the to-do drawer or the queue under the chat
  no longer shrinks the chat to nothing. The chat keeps four rows of text
  and still scrolls; the docked lists give up their rows first, showing
  fewer entries behind `+N more` or just their header. At normal sizes
  nothing changes.
- The queue cut down to its header counts every entry in `+N more`, not
  one fewer.
