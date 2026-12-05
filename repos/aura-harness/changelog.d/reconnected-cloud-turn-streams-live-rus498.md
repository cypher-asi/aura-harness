### A cloud turn reconnected to after Aura reopens streams live

##### Fixed

- A cloud turn that kept running while Aura was closed showed only
  "Thinking…" and a growing timer after Aura reconnected to it: no
  thinking text and no steps until the turn ended. A node from before
  the replay marker never told the hub where its replay of the run
  ended, so the hub kept the stream quiet for the whole turn. The hub
  now treats the replay as over once the socket goes quiet for 500 ms
  or has been open for 3 s, whichever comes first (or at the node's
  marker, if that comes sooner). It then shows the chat from the record
  and streams the thinking and steps live.
- When the hub can't attach to a reconnected turn's stream, the chat
  now says so once ("Could not attach to the turn's stream … trying
  again") instead of showing a bare timer. Each failed try is logged
  at info.
- Reply text that keeps streaming after a chat is reloaded mid-reply
  is now shown in a new reply block instead of being dropped, in the
  terminal and desktop chat alike.
