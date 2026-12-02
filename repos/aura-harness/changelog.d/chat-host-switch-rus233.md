### Native chat, phase 2: the chat can be handed to the front end

##### Added

- A front end can now draw the chat's conversation itself: the terminal
  UI still lays it out (so scrolling and jumps keep working), leaves its
  cells blank and hands over the conversation as a document with where it
  is scrolled to. Menus and dialogs stay drawn over it. Links still open
  only when they are web or mail links, and an attached file is shown in
  its folder, never run. Off by default; nothing looks different yet
  (`docs/desktop-native-chat.md`).
