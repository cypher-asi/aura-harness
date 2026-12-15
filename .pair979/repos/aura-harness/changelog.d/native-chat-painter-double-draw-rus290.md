### A streaming reply with code no longer brightens its shades

##### Fixed

- In the desktop's chat, a reply streaming in with a code block no
  longer draws its inline code's shade and the code box's corners
  brighter than they should be. Each frame now keeps exactly the
  shapes it painted before, so the frame looks as it does when the
  reply is drawn from scratch. The desktop's streaming test again
  checks the chat as well as the rest of the window.
