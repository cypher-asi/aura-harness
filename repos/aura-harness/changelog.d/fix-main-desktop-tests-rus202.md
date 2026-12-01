### The side panel plan test opens TASKS itself

##### Fixed

- `test_active_plan_shows_in_the_side_panel_not_above_the_input` failed
  on main since a plan stopped switching the side panel to TASKS
  (d35154b4, pushed outside the merge queue): it opens TASKS itself
  now, and checks the plan shows there as before.
