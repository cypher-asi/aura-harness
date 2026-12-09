### The app's look comes from zui's Aura theme

##### Changed

- The terminal and the desktop build their zui themes on the Aura theme
  (`zui::kit::aura`) and take Aura's colours through its one role
  table, so the colours are no longer mapped twice. The cyber palette's
  colours are defined once, in zui.
- Text in the terminal's kit-styled dialogs, forms and billing page is
  the style guide's primary text, `#f2f2f2`, instead of silver
  `#b3b3b3`.
- The desktop's zui theme takes the guide's surface (`#242424`),
  selected fill (`#383838`, with white ink), warning (the accent) and
  error colours; the title bar's front tab keeps its `#383838` fill.
- The desktop chrome's title classes are `panel-bar-title` and
  `panel-bar-title-text`, no longer sharing a name with the kit panel's
  title.
