### The chat runs down to the line, ends on a large runway, and a sent message comes to the top

##### Changed

- The chat no longer keeps a blank row over the input or the to-do drawer. Scrolled up, its text now runs right down to the line and is cut there, in the terminal UI and the desktop app. Before, a fixed blank band stayed between the text and the line at every scroll position.
- Instead, the chat ends with a large blank runway that scrolls with it. It is at least half the chat's height, or more when that puts your latest message at the top of the view. Scrolled all the way down, a large gap shows under the last line. The TERMINAL tab still runs down to its prompt.
- Sending a message scrolls the chat to its end, so the message sits at the top of the view, even when you had scrolled up, and a message that waited for a busy agent comes to the top once it shows. The reply streams in below it with the view still. Once it reaches the middle of the chat, the chat follows it there without jumping. Scrolled up, the view stays where you put it.
- This reads the request as: no gap between the chat and the line; a sent message scrolled to the top; a runway at least half the view tall at the end, not a whole view, so the end never shows a blank screen. The share is one constant (`RUNWAY_SHARE`) if the user wants it larger.
