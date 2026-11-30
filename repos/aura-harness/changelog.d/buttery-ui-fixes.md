### Keys show before the agents' updates, and TRACE stays quick in long sessions

##### Fixed

- The TRACE tab no longer slows the UI down as sessions grow. Every step
  an agent took was looked for among all the steps kept, up to 300 for
  each agent, and the tab's rows were listed again, even with the tab
  closed. Now a step is found at once, and the rows are listed when the
  tab is drawn or used.
- TRACE no longer leaves a finished step showing as running. When the
  UI was behind, a step's update was dropped; now it is sent once the
  UI has room, as the step last was.
- A key shows before the updates the agents sent meanwhile, in the
  terminal and the desktop app. Up to 4 ms of updates were applied
  between a key and the frame that shows it; now they are applied after
  that frame. Under a flood of keys they still go in at least every
  50 ms.

##### Changed

- An open channel no longer reads its members' task folders from disk
  whenever one of their tasks changes or a member joins. The TASKS tab
  shows the tasks of the folder the agent on screen works in, as it did.
- Assigning work in a channel with cloud members holds the app up less.
  Whom each member can reach is worked out for all of them at once,
  reading each channel from disk once instead of once for every member.
