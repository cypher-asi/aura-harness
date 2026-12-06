### The plan card lists its to-dos as TASKS does, grouped by phase

##### Changed

- The open plan card in the chat lists its to-dos as the TASKS panel
  does: the same mark for each status (☐ not started, ◐ in progress,
  ● done, ⊘ cancelled) in the same colors, font and spacing. A to-do
  that wraps starts its further lines under its words, where they used
  to start under its mark. The list starts a full line under the
  overview, where it sat right under it.
- The card groups its to-dos under a bold header per phase.
  `create_plan` takes an optional `phase` on each todo, kept in the
  plan's frontmatter and while the plan is built; a plan without it is
  grouped by its to-dos' `Phase N:` prefixes, and a plan with no phases
  stays a flat list.
