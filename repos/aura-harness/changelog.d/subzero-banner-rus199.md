### An empty channel's banner in the Sub-Zero style

##### Changed

- An empty channel now shows its slug in the figlet "Sub-Zero" style
  (five rows of slanted `/\ \` strokes) when it fits the chat, in the
  theme's primary color. The sample's letters match it exactly; every
  other letter, digit and `-` was drawn by hand in the same style. When
  it doesn't fit, the banner falls back as before: the block font,
  large then small, then broken after the slug's hyphens, then plain
  `#slug`.
