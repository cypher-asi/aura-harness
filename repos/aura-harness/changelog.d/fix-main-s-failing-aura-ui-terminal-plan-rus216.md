### The active plan's side panel test opens TASKS itself

##### Fixed

- `renderer::tests::side_panel_tabs::test_active_plan_shows_in_the_side_panel_not_above_the_input`
  failed on main once a new plan stopped switching the side panel to
  TASKS. The test now opens TASKS before the plan arrives, so it checks
  the plan in the side panel again instead of finding the plan bar.
