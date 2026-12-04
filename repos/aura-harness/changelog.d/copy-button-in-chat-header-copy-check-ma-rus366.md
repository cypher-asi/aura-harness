### Copy button in chat headers copies and shows a check

##### Fixed

- Desktop chat: a click on the copy button in a boot console's header
  copies the console's log instead of folding or unfolding the console.
  The rest of the header still folds it. The button shows that it
  copied for 2 s, then goes back to the copy icon.
- Terminal chat: a code block's copy button stays lit under the pointer
  after a click while it shows the check.

##### Changed

- Every copy button's copied state is Carbon's check mark
  (`Icon::Checkmark`, U+10F023) wherever icons are drawn; a terminal
  still shows `✓`.
