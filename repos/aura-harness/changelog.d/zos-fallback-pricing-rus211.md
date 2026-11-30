### zOS fallback calls are counted as zOS usage

##### Fixed

- Calls the plan-limit fallback (`AURA_PLAN_LIMIT_FALLBACK=zos`, `/model fallback zos`) runs on a Claude model's aura-router twin are now recorded under the twin (`aura-X`) instead of the `claude/X` model asked for. They are priced at the model's list price as before, but a reply's footer and `/cost` now count them under aura-router (zOS) rather than the Claude plan, and the tokens table gives them a row of their own.
