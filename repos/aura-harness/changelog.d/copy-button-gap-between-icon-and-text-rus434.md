### Copy button has a gap between its icon and its label

##### Fixed

- The labelled copy button now has a blank column between its icon and
  `Copy` (and `Copied`). This applies everywhere it appears: on a merge's
  `OUTPUT` heading, on code blocks, on boot logs, on headings and in the
  LOG tab, in both the desktop app and the terminal. Before, the desktop
  drew the icon over the only space, so the icon touched the word.
  Buttons with an icon and a label now follow the row rule, an icon
  column then `ICON_GAP`. `→ Send Now` and the Launch button get the same
  gap. The gap lights and takes the click along with the icon and the
  label.
