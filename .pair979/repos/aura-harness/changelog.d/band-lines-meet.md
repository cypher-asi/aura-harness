### A list's lines meet with no line of background between them

##### Fixed

- On the desktop, a list whose lines share its panel's height at a
  pitch of part of a pixel, such as MEMBERS, no longer shows a dark
  line between two of them, across a hovered or selected item and the
  panel's side borders. Each line is painted on whole pixels, from
  where it starts to where the next one does.
