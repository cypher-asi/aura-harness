### The desktop has one chat: the grid's chat and its switch are gone

##### Removed

- `AURA_DESKTOP_NATIVE_CHAT=0` no longer brings back the old chat drawn
  in terminal cells. The desktop always draws its chat natively.

##### Fixed

- The desktop's chat scrolls by the pixel with the wheel and the
  touchpad again. It had been moving a whole row at a time, because the
  window took the blank cells left under the chat for something drawn
  over it.
