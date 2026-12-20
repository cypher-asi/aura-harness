### A test for the blank chat of a working member

##### Changed

- A test now covers a member that was already working when the app
  started and is then opened from MEMBERS. When the session answered
  with only "chat ready", that chat said "No messages yet. Type below
  to start." while the member's row said it was thinking. The test
  shows that answer leaves the chat blank, and that the session's
  current answer (marked busy, then the member's history) shows the
  history instead. An app built before the earlier fix needs a rebuild
  and restart to pick it up.
