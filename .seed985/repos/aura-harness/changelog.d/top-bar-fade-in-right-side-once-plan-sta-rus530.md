### The chat bar's right end fades in once the agent's plan is known

##### Changed

- Opening or switching to an agent no longer shifts the right end of the
  desktop's chat bar. Its info (the agent's code and kind) and its PLAN
  button are held back until the session sends the agent's plan, then
  fade in together where they stay, over the chat's own 180 ms fade. A
  plan created or cleared later fades the end in again rather than
  moving it. If no plan arrives within a second, the end shows anyway.
  A failed switch shows the kept agent's end at once.
- `PaneChrome` carries `end: BarEnd` (`Shown`, `Hidden` or `Fading`),
  which the desktop draws through a zui opacity layer. While it is
  `Hidden` the PLAN box can't be pressed.
