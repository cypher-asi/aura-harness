### A plan's progress moves while a long step runs

##### Changed

- A member's plan count now moves within a step as its sub-work finishes, instead of sitting still until the whole step closes. While the step under way has finished sub-work, the share of that step done follows the count: `8/12 · 50%` reads 8 steps done and the ninth half done. A step with no finished sub-work reads `8/12` as before. The plan bar over the to-do drawer, the TASKS panel's plan header and the SWARM row draw it the same way in the terminal and the desktop app (`aura_ui::events::progress_label`).
- The hub works the share out from signals it already gets live (`factory::step_work`): the member's own todo items that are not plan steps, and the `task` calls it hands to helpers finishing. A call that names a todo, a detached one and a failed one are not counted. The share never goes back, never reaches 100% (only the step closing moves the count on) and starts over at the next step. The row is sent again as each piece finishes, not on a poll.
