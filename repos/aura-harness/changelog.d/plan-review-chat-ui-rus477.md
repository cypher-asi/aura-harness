### `/plan` review in the channel's chat

##### Added

- A review bar above the input of a coordinator's chat lists each plan
  waiting for review, with Open plan, Edit, Proceed and Cancel. Edit puts
  the plan in the input: Enter proceeds with your edits, Esc stops.
  Cancel asks once more before it archives the member.
- "proceed", "go ahead" and the like, or `/build [code]`, typed in the
  coordinator's chat proceed with a waiting plan.

##### Changed

- A bare `/plan` in a channel's chat puts `/plan ` in the input and says
  what it does instead of starting a planner; `/mode plan` still does.
