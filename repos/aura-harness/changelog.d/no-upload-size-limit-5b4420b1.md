### File uploads have no size limit

##### Changed

- A file attached to a message can be of any size; a file over 10 MiB,
  or attachments over 10 MiB together, used to be refused ("the limit
  for a file is 10 MiB"). The limits on how many stay: 10 attachments
  and 5 images a message.
- A large file no longer passes through the app's memory. Attaching one
  doesn't read it, so the input doesn't stall; it is copied from disk
  into the app's store and the agent's workspace in steps, off the event
  loop. Moving a 300 MiB file peaks at about 1 MiB of heap.
- A cloud member gets its files before its prompt, in 1 MiB parts that
  pick up where a dropped link left off, instead of inside the prompt's
  one frame. The chat's status line says how far along a file is.
- The durable copy of a file over 4 MiB goes to aura-api in parts, in
  the background, once aura-api is deployed with them; until then such a
  file stays on this computer and the message still goes.
- An image over 3.75 MiB, the most the model takes, is attached as a
  file instead of being refused.

##### Fixed

- A message with attachments typed into the app while it drives a hub on
  another machine was dropped without a word when it didn't fit the
  link. Its chat now says it was not sent, and why.
