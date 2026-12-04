### A pasted image's `[image N]` is one object in the input

##### Changed

- In the chat input, on the desktop and in the terminal, a pasted or
  attached image's `[image N]` (and a file's `[file N]`) is drawn in the
  theme's accent and edits as one character: one Backspace right after
  it or one Delete right before it removes the whole token and its
  preview in the ATTACHED strip, the arrow keys step over it, typing or
  clicking never lands inside it, and deleting or cutting a selection
  takes whole tokens with their images. Before, the token was plain
  text deleted a letter at a time, its preview stayed behind, and
  retyping it brought the image back.
- Clicking an image's token opens the image as clicking its preview
  does; on the desktop the pointer is a hand over it.
- The preview's remove button takes every copy of its token out of the
  text, not just the first. A `[image N]` typed with no image under it
  stays plain text.
