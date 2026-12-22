### Cloud coordinator without a desktop session

##### Changed

- A cloud hub with an explicit `hub:agent-launch` grant uses its own key to start and reclaim managed coordinators and members. It can dispatch turns with an explicitly selected Gateway model without a desktop login. The hub refreshes short-lived tokens, not the owner's grant. It never falls back to a desktop subscription or a local agent.
