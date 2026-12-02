### Notices open in a box of their own under the right panel

##### Changed

- A notice opens a bordered box at the bottom of the right column's
  lowest panel, as wide as the panel and on its background, with its
  words in the content face. The panel's bottom border rises to make
  room, drawn over the panel's rows rather than pushing them up, so
  nothing in the panel moves. The words fade in once the box is open,
  fade out when the notice is done, and then the border goes back down.
- Notices that come one after another take turns in the box. The one
  on screen goes after a short look once another is waiting, the border
  moves only when the next one needs a different height, and the box
  closes after the last. A key pressed partway through a fade, or a
  notice posted as the box closes, carries on from where the motion was
  instead of starting over or jumping.
- The rows under the box take no hover, click or right-click while it
  is open. Without a right column, or with too little room in it, a
  notice stays on the footer line.

##### Fixed

- In the desktop app, the list under a notice no longer shows through
  its words, and the screen emptied around a modal, such as an approval
  request, no longer shows the projects list behind it.
