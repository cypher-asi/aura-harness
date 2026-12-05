### Popups no longer move what is under them

##### Fixed

- Opening a right-click menu (the input's Cut/Copy/Paste menu, the chat's
  Copy, a project, agent, channel, queue or to-do row's menu, a dropdown)
  or hovering a popup (a channel's agents-at-work card, a member card, the
  context card, the slash and mention menus) no longer moves or rewraps
  the text, lists or chat under it in the desktop app.
- Cause: popups were drawn into the cell grid before the frame was
  recorded for the desktop, so the desktop laid out its proportional
  text, list rows and chat around them. Text beside a popup restarted at
  its grid column, prose rows it touched fell back to the grid, and a chat
  scrolled by part of a row snapped to whole rows.
- Now the frame is recorded with the popups lifted off, and the desktop
  paints them as a layer of their own over a frame that is exactly the
  one with no popup open (`Overlay` in `aura-ui-terminal`).
