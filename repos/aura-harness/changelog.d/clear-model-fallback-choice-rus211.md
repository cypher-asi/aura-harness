### Added

- `/model fallback default` drops an agent's own plan-limit fallback choice, in memory and on its agent registry row, so the agent follows `AURA_PLAN_LIMIT_FALLBACK` again, also after a restart. `/model fallback` alone now says whether the agent follows the default or has a choice of its own.
