### Fixed

- Unit tests no longer see the desktop supervisor that started the app
  running them: `cargo test` run by a supervised app (its merge queue, an
  agent's shell) inherited `AURA_SUPERVISED`, which added the
  supervisor's row to every channel's MEMBERS and broke
  `summaries_list_the_coordinator_first_with_its_agents_beside_it`.
