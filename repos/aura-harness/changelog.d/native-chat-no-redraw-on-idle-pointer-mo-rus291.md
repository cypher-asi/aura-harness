### The desktop chat stays still under an idle pointer

##### Fixed

- Moving the pointer over plain text in the desktop's chat no longer
  redraws the window. A frame is drawn only when what the pointer is on
  changes how the chat looks, as when it moves onto or off a link or a
  copy button.
