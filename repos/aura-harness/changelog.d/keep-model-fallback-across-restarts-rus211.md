### Changed

- An agent's `/model fallback` choice now survives a restart. It is kept on the agent's row in the agent registry (the `agents` family of the agent-state database), and both `zos` and `off` win over `AURA_PLAN_LIMIT_FALLBACK`, which stays the default for agents that never chose. Cloud agents get their kept choice with their turns as before.
