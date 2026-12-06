### The text-select cursor over selectable text in the desktop window

##### Changed

- In the desktop window the pointer is the text-select cursor (the
  I-beam) over every piece of text a drag selects: the chat's messages,
  the input's text, the search fields, and the text of the side panel,
  the Record panel and the views over the chat. Before, only the chat's
  messages showed it and the rest kept the arrow. Links and buttons in
  or over text still show the hand.

##### Fixed

- A drag that selects text keeps the I-beam until the button comes up,
  even when the pointer leaves the text, crosses a link or the tab bar;
  letting go shows what is under the pointer at once (a link's hand),
  where before the cursor stayed as it was until the pointer moved.
