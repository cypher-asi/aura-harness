### The desktop overview shows the current desktop larger, with no outline, and zooms more smoothly

##### Changed

- In the desktop app's overview (the box left of the tab bar's `+`),
  the desktop you're on is now drawn 1.4 times the size of the others
  instead of being outlined in green. The others sit either side of it
  on the same middle line, never overlapping, with one desktop or many.
- Switching desktops while the overview is open (arrows, wheel, swipe,
  drag or the tab bar) glides the larger size from one desktop to the
  next: the two trade size, so the row stays put.
- Zooming out to the overview and back in now takes 350 ms on an
  ease-in-out curve, both ways, instead of 150 ms eased out only, so it
  starts and lands gently rather than snapping.
- Picking a desktop grows it back to the whole window from the slot it
  is drawn in, with the row holding still around it.
