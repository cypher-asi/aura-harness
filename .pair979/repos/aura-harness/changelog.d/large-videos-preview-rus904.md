### Videos and other media open at any size in the file view

##### Fixed

- Clicking a generated video, sound, image or 3D model in the chat or
  Sandbox panel now opens a card instead of "Too large to preview (N
  bytes)". The card shows what the file is (`Video · MP4 · 1280×720 ·
  0:08 · 7.89 MiB`), and Enter, `o` or a click plays it in the system
  player, which streams it from disk. The file is never read into the
  app, so a clip of hundreds of MB opens straight away. Before, the file
  view tried to read any file as text, which capped it at 1 MiB, so an
  8 MB clip could not be watched.
- A text file over 1 MiB now shows its first 1 MiB, cut on a whole line,
  and the header says how much of the file that is (`FIRST 1 MiB OF 12
  MiB`). Before, it showed only a "too large" note. A large binary file
  says "Binary file".

##### Security

- Only a file whose extension and first bytes both match a known media
  format goes to the system player, so a program or script with a
  video's name is never opened. On Windows, a path that `cmd` would read
  as a command is refused.
