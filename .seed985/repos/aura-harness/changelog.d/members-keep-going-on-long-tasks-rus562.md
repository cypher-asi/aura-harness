### Members keep going on long tasks

##### Fixed

- Cloud members no longer stop partway through a long task saying their budget is gone.
  That budget was a cap of 300 model calls per turn, which only cloud members had. The hub
  now asks a cloud member's node for no step limit, as members on the user's computer
  already run. Context is compacted as it fills, as before.
- The iteration-limit warnings that agents with a cap still get no longer say "wrap up
  immediately ... and stop". They name the limit as a cap on model calls, say context is
  not the limit, and ask the agent to finish the change in hand.
- A member's `<channel>` block tells it that its context is compacted and its turns have
  no step limit, so it never stops or hands work back because context, tokens or budget
  seem low. Spend limits (`AURA_TUI_MAX_TURN_COST_USD`, `credit_budget`) are unchanged
  and name themselves when they stop a turn. See `docs/agents.md`, "Long tasks".
