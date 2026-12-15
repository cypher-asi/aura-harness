### Chat images open full screen, and thumbnails lose their gray box

##### Added

- On the desktop, a click on an image in a message, in the channel's chat or in a member's chat, opens it full screen: the app dims under it, the image shows as large as the window allows with its shape kept (never enlarged past its own pixels), with its name, `n of N`, type and size under it. It fades in and out with the app's fold motion. Esc or a click anywhere off the image closes it; Left and Right still step through the chat's images. While it is open nothing under it answers the pointer.
- An image thumbnail lights under the pointer: its border darkens and a light veil covers it, with the hand cursor. The click opens the image and starts no text selection.

##### Changed

- An image thumbnail in the desktop chat is sized to the image's own aspect ratio (at most six rows tall and twice that wide) instead of sitting in a larger 4:3 gray box with bands round it. The gray fill is gone; a thin gray border hugs the image itself. Its size is read from the image's header, so the message no longer moves when the thumbnail loads.
- With the chat drawn by the desktop, the image viewer is no longer a bordered modal over an emptied screen (`HostedImage::body` is now the whole screen); the terminal keeps the modal.
