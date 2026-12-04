### Chat messages read like Slack's

##### Changed

- In both the desktop app and the terminal UI, each group of messages
  from one author now opens with a Slack-style row: an avatar on the
  left (an empty square with a rounded border for now; a 4 by 2 box of
  border characters in the terminal), the author's name, and the time
  in grey (`12:58 PM`, with the date on another day). The message sits
  under the name, lined up with it rather than under the avatar.
- Every author gets the same row: your own messages (named by your
  zOS sign-in, or `You`), the agent or channel coordinator, and any
  member's post. Messages from one author within 10 minutes of each
  other share one header; the harness's notices never break a group.
- Your messages no longer sit in a frame or start with `→ `.
