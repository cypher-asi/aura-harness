### Live details for the running tool and injected messages

##### Added

- A click on the chat's working line while a tool call runs
  (`Running run_command…`) opens that call in the conversation, with its
  group, in the terminal and the desktop app; a second click folds it.
  Open, it shows the tool's name, its whole input (for `run_command`
  the command and its folder, `in the workspace root` when none is
  given) and its output as it arrives, up to 200 lines, or `No output
  yet.`. It stays open once the call ends, showing its result.
- A message from another agent given to the running turn now shows as
  an inbox message that opens: `COO7 wrote: … · added to the running
  turn`, then who sent it, the delivery, when it arrived and the whole
  body (`UiCommand::MailSteered`).

##### Changed

- An open tool step starts with a `tool: <name>` line, and a running
  one shows up to 200 lines of its output, with a note when earlier
  output is not shown.
