### Notes on the desktop

##### Added

- The Notes editor, its search row and its name fields take an input
  method on the desktop: what is composed shows at the caret, underlined
  and wrapping with the text, the candidate window sits under the caret,
  and the text is typed once committed (CJK, dead keys).

##### Fixed

- CJK and other wide characters in a note show whole: the editor
  measured each char as one cell and cut the end of a line holding them.
