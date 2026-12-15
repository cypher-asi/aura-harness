### The chat moves with the to-do drawer as it opens and closes

##### Changed

- On the desktop, when the to-do drawer (or the QUEUE panel) under the
  chat opens, closes, expands or shrinks, the chat's messages now move
  with it frame by frame, on the drawer's own fold motion, instead of
  being covered by it or jumping to their new place at the click. The
  chat's bottom edge stays on the drawer's top border the whole way.
- A chat scrolled to the bottom keeps its newest message right above the
  drawer and stays at the bottom. A chat scrolled up moves from exactly
  where it was to where it rests, and is never drawn over the drawer.
