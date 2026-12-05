### The title bar, the lightbox and the overview are drawn through zui

##### Changed

- The desktop's title bar, image lightbox and desktop overview are zui
  components: their logic, node tree and look (tokens and rules over
  the zui kit's) apart, painted through the window's zui painter. They
  look as before, checked against pixel goldens recorded before the
  move. The lightbox and the overview open and close on a zui
  `Presence`, and the overview's outline glides on a zui `Transition`.
- Closing the image lightbox while it is still opening now fades it out
  from where it got to, instead of first jumping to fully open.

##### Added

- A test fails when a UI file draws quads or cells outside zui and is
  not on the list of files left to migrate, each tagged with the batch
  that moves it.
