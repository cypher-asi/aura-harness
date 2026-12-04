### Shimmering text keeps its width in the desktop app

##### Fixed

- A shimmering label in the desktop app's proportional text, such as
  "Working on 1 active · 1 done" in the channel side panel's TO-DO
  header, no longer bounces while the band sweeps it. Each colour of
  the band used to be laid out as a separate piece of text. That lost
  the kerning between letters and rounded each piece's width on its
  own, so the label and everything after it shifted by a pixel from
  frame to frame. A run of content text is now laid out once for each
  font, and each glyph is coloured afterwards. Every frame puts every
  glyph where the plain text has it.
