### Inline code in chat sits on a gray box again

##### Changed

- Inline code in chat messages (`gh auth login`) is drawn on the code
  block's gray again, at the user's request, reversing the Dec 4 change
  that left it unshaded. In the desktop chat the box leaves 4px above
  the code's capitals and below its baseline at the default size,
  scaled with the font size, and message lines are 2px taller so boxes
  on adjacent lines never touch. The terminal UI fills inline code's
  cells with the same gray. Paths, commit hashes and agent codes stay
  unshaded.
- A fenced code block in the desktop chat ends a full row below its last
  line, matching the row its language and copy button take above.
