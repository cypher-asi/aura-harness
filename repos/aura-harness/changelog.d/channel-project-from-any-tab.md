### A channel can be given any project, and a folder is never two projects

##### Fixed

- On the desktop, the channel form's Project chooser now offers every
  project, not only those of the tab it was opened in, so a channel can
  be moved to a project another tab holds.
- Picking a folder through "New project" that is already a project, in
  this tab or another, selects that project in the form. Before, the form
  stayed on "New project" and could not be saved.

##### Changed

- Opening a folder inside a project's git checkout (such as `repos/app`
  in a project on the repo's top folder) opens that project instead of
  adding a second one for the same repo, and says which project it is.
  A folder outside git, or a separate checkout inside the project (a
  worktree or nested repo), is still a project of its own.
