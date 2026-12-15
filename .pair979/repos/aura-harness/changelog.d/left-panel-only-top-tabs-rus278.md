### Left panel: the top tabs only, with no section headings under them

##### Fixed

- The left panel's body showed every list's heading stacked around the
  shown tab's list. On CHANNELS, for example, PROJECTS, AGENTS,
  WORKFLOWS, INTEGRATIONS, BENCH and ARCHIVE were listed under "+ New
  channel". This was the accordion from the app restructure, which was
  kept when the top tabs came back. Each tab now shows only its own
  list, filling the panel from the bar down, on the terminal and the
  desktop. The bar is unchanged: CHANNELS, PROJECTS, AGENTS and
  WORKFLOWS as labelled tabs, then ARCHIVE's, INTEGRATIONS' and BENCH's
  icons. Alt+1 to Alt+7 keep their numbers.

##### Removed

- The agents panel's section accordion and the state behind it:
  `renderer/agents/sections.rs`, `AgentsTab::SECTIONS` and
  `section_index`, `App::set_section_headings`, `App::section_count`,
  `PanelAreas::agent_sections`, and the `len` helpers on the
  integrations and workflows state that only counted for its headings.
