### File paths in the chat open their files, and every plan step opens its plan

##### Added

- A file path an agent writes in the chat (`src/lib.rs`, `.aura/plans/x.plan.md`, `src/lib.rs:42`) is now a link, in the terminal and the desktop app. A click opens the file over the chat as a `read_file` step does, at its line when one is given; a plan opens as a plan document. It works for cloud agents too, reading the file from their machine. A right click copies the path.
- Only paths inside the workspace of the agent on screen open. One that leaves it, or names no file, shows a notice instead. Directories and branch names stay plain text.

##### Fixed

- Clicking a cloud agent's `create_plan` step opens its plan instead of the step's raw output, and a plan still being written opens as the call describes it.
