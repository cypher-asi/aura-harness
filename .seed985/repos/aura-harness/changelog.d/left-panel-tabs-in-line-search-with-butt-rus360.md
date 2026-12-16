### Every left panel tab starts with a search row, its + making new items

##### Added

- Every tab of the left panel (CHANNELS, PROJECTS, AGENTS, WORKFLOWS,
  BENCH, ARCHIVE, INTEGRATIONS and the vault) now starts with a search
  row, one list row tall: click it and type to keep only the items whose
  name holds what you typed, ignoring case and surrounding blanks. An
  empty query shows everything, and a query that matches nothing says
  "No matches." quietly. Each tab keeps its own query while you switch
  tabs. Enter leaves the row keeping the query, Esc empties it, and a
  click anywhere else leaves it. While a query filters PROJECTS,
  CHANNELS or ARCHIVE, folded projects, groups and days are searched and
  shown open, and dragging rows to reorder them waits until the query is
  cleared.

##### Changed

- The "+ New channel", "+ New project", "+ New agent", "+ New workflow",
  "+ New bench" and "+ Add secret…" rows pinned to the bottom of the
  left panel are gone: their + now sits at the right end of the search
  row, lined up with a project's +, and does what the row did. ARCHIVE
  and INTEGRATIONS have nothing to make, so their search row has no +;
  INTEGRATIONS keeps "› Vault" at the bottom.
