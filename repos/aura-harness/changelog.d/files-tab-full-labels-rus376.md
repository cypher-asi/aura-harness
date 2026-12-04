### The side panel's SANDBOX tab is FILES, and its labels show in full

##### Changed

- The side panel's SANDBOX tab is now FILES (`FLS` on a narrow bar), and
  `/files` reads "Toggle Files panel". `/sandbox` still works.
- PROCESSES is now an icon tab, a pulse (`Icon::Activity`, Carbon's
  `activity`, U+10F024; `∿` in a terminal), just left of HOST's computer.
  It is lit, hovered and clicked like the other tabs. This makes room for
  FILES, REPO, TRACE and TASKS to show in full.
- A tabbed bar that ends in buttons makes the buttons tighter before it
  shortens a tab label. A 150-column terminal now shows the side panel's
  labels in full.
- In the desktop app the right column opens at least 42 columns wide
  while the Chat panel has room, so the side panel's labels and a
  channel's MEMBERS, INFO, QUEUE, TASKS and HISTORY show in full at
  1280–2880 px windows. A divider you dragged keeps its place.
- An empty Files tab says "The workspace is empty." or "No workspace yet."
