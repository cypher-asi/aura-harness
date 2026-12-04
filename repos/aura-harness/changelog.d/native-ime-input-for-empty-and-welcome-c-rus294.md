### Native chat input in every chat state

##### Fixed

- Desktop: input methods (ibus, fcitx5, the Windows IME) now work for the first message of a chat. A chat with no messages, one still loading its history, an empty channel's welcome and the TERMINAL tab's prompt draw their input natively, as a conversation's input is, so text can be composed at the caret, committed once and sent there. Before, they kept the grid's input, which took plain keys only.
- Desktop: an image attached in a chat with no messages yet shows its thumbnail in the ATTACHED strip instead of blank cells.
