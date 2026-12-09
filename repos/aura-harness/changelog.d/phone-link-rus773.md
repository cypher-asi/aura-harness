### The phone link: share channels with the phone app

##### Added

- With `AURA_PHONE_LINK=1`, `AURA_API_URL` set and a zOS sign-in, the app shares its channels with the AURA phone app through aura-api's device relay. Each channel carries its recent timeline, the reply being written, whether its coordinator is working, and the tool calls waiting for approval.
- A phone can send a message to a channel's coordinator, allow or refuse a waiting tool call (the card closes here too), and stop the coordinator's turn.
- System rows, thinking and tool arguments or output never leave this computer. While the link is off (the default), nothing is shared. See `docs/native-app.md`.
- `aura-ui-relay`, the relay's wire types and its aura-api client, which the phone app shares.
