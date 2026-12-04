### Programmed agents: the supervisor and the merge runner

##### Added

- Programmed agents: permanent agents whose behavior is code. `merge-runner`
  and `supervisor` are listed in AGENTS after the LLM agents, with
  abbreviations from the same registry (`MRU`, `SUP`), and have no Start,
  Edit or Delete. Each running one is an instance with a code (`MRU1`,
  `SUP1`), a state (running, idle, stuck, stopped), where it runs, its start
  and its log. See `docs/programmed-agents.md`.

##### Changed

- MEMBERS codes the merge runner and the supervisor as their instances
  (`MRU1`, `SUP1`, was `MQ`, `SV`), and lists no supervisor when none runs.
- A merge runner is stopped from its instance; the HOST tab's `stop queue
  runner` button is gone, and its runner rows are named by instance code.
  `/cloud stop-runner` still stops every runner.
