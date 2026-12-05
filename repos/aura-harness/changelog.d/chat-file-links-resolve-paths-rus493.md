### Chat file links open the file a shortened path means

##### Fixed

- Clicking a file path in a chat message now opens the file it means,
  not only a path from the workspace's root. A path from a project of
  `repos/` (`crates/ui/aura-ui-terminal/src/lib.rs`) or the end of a
  file's path on whole segments (`aura-ui-terminal/src/lib.rs`) opens
  that file; before, both said the file was not in the workspace.
  When several files match, a menu lists them to pick from; "No file"
  shows only when none does. The workspace's files are listed on a
  thread of their own, never on the UI thread. A cloud agent's path is
  looked up in its project's folder on this computer and the file found
  is read from its machine.
