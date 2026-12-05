### Collapsibles animate when their list runs past the panel

##### Fixed

- Folding or opening a section whose list is longer than its panel, as
  MEMBERS' ACTIVE is in a busy channel, now moves smoothly instead of
  switching in one frame. Closing, the section's rows shrink and what
  comes after them rises from below; opening, they grow in and push what
  came after them down out of the panel. This is the same for every
  collapsible in the side and left panels and the drawers under the chat,
  after members join or leave, and when the fold is turned back part way.
  Before, when both the frame before the click and the frame after it had
  rows of their own under the section, only one frame's rows were drawn,
  so the others vanished or appeared at once.
