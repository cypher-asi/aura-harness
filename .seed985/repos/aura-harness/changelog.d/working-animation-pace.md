### The loading animation while an agent works keeps a quicker pace

##### Fixed

- Spinners, the light across a working line, and the ring beside a running
  task or process were slow wherever an agent was working. A spinner
  turned every 50 ms, or every 150 ms when it was all that moved; the ring
  took 3 to 10 seconds a lap; the light crossed 20 characters a second.
  They now step every 25 ms while the app has time to spare: a spinner
  turns and the ring moves each step, and the light crosses two
  characters. As the app gets busier, with work of its own or on a machine
  that leaves it little time, they slow to a step every 50 ms and then
  every 100 ms, and speed up again once it eases.
- The terminal takes both of a tick's steps at once and draws one frame
  for them. On the desktop, a step between ticks retouches the quads
  already on screen instead of drawing the whole interface again, and
  sends the GPU only the quads that changed. While a notification or a
  fade shows, both steps come with the tick, so the window is not drawn
  whole 40 times a second.
- On the desktop, text that blinks on a background of its own and a few
  Nerd Font icons were animated as if they were part of the loading
  animation, and copying a spinner or ring gave private-use characters in
  its place. They now stay as they are, and a copy holds the spinner or
  ring as it showed.
