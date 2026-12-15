### Fixed

- Restart recovery reconnects to a cloud turn that survived even when its saved run marker is missing, streams its live tools and reply, and keeps a marker for the next reconnect instead of queuing another recovery prompt behind it.
- Cloud waits show the running turn's activity, tool failures and time without progress. Waiting, reconnecting and provider retries appear in the chat instead of “Thinking”; skipped node updates are reported as deferred.
