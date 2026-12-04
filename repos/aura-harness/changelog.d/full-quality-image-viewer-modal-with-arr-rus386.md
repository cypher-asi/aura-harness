### Images open full size in a viewer, with the chat's others a Left or Right away

##### Added

- Every image uploaded is kept twice in the app's upload store: the original, byte for byte, and a thumbnail beside it (`.<name>.thumb.png`, at most 512 px a side, never enlarged). A chat read back shows the thumbnail inline; images sent before this fall back to their original.
- Clicking an image in a sent message or in the ATTACHED strip opens the image viewer: a modal as large as the screen allows with the image centered, its name, `n of N` and a close button on the top border, and `‹ type · size ›` on the bottom one. Left and Right step through the chat's images in message order, then the input's, and stop at the first and the last; Home and End jump; Esc, `q`, the `✕` or a click outside close it; `o` opens it in the system's viewer.
- The desktop paints the viewer's image from the original at the screen's own pixels, shrunk with Lanczos3 and never enlarged, from a texture of its own. The terminal shows the same modal and keys, the image as cells or Kitty pixels.
- The modal close button (`Modal::closable`) leaves a rule between a dialog's meta and itself.

##### Changed

- An image no longer opens in a low-resolution view over the chat panel (`DetailView::Image` is gone).
