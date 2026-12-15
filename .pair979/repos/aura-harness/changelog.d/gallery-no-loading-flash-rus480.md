### Stepping through images no longer flashes a loading icon

##### Changed

- In the desktop app's image viewer, stepping forward or back keeps the current image and its caption on screen until the next one is ready, instead of flashing the image icon in between. The loading icon appears only when an image takes longer than 300 ms, and an image that can't be read still shows its faint icon at once. Quick presses in a row land on the last image picked, never one skipped past, and the last three images are kept so stepping back to one is instant.
