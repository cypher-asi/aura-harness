### A gap at both ends of the chat, and a sent message's reply followed once it fills the view

##### Changed

- The chat now keeps a blank gap, the size of the gap between two messages, above its first message and below its last line. The gap is part of what scrolls: you see it only when scrolled all the way to the top or the end, and scrolled partway the text runs right up to the header and down to the input or the to-do drawer. This applies to a channel's chat, a member's chat and an agent's chat, in the terminal UI and the desktop app; the TERMINAL tab stays flush to its prompt.
- A message you send comes to the top of the chat, one gap under its top, even when you had scrolled up. Its reply fills in below it into the space held open there, and once the reply grows past the bottom the chat follows it, keeping the gap under the latest line, without jumping.
