### A modal form in zui-kit

##### Added

- `zui_kit::Modal`: the standard dialog that makes or changes something.
  It holds a title, text, secret, choice and action fields, a status line
  and Cancel and Confirm buttons. Escape cancels, Ctrl+Enter confirms,
  Enter goes to the next field and confirms on the last one, Tab and the
  arrows walk the fields and buttons, and Left and Right cycle a choice.
  A confirm with an empty required field, or a field with an error,
  focuses that field and says what is wrong instead. `Modal::body` draws
  it without its card for a host that frames it itself.
- The `button` rules' `dialog` and `primary` variants: a dialog's focused
  button on the selection fill, its primary one in the accent.
