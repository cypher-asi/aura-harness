### Chats remain usable while cloud machines reconnect after a restart

##### Fixed

- Reconnect saved cloud machines outside the UI event loop, keeping chat
  history, switching and local input responsive while the cloud is unavailable.
  Cloud work waits in its queue until reconnection completes. Interrupted
  turns remain saved even if Aura quits again while reconnection is pending.
- Keep cloud assignments and unfinished turns when machine lookups fail due to
  sign-in or network trouble, and retry without moving their work onto this
  computer. Only a confirmed missing machine returns its agent to local work.
