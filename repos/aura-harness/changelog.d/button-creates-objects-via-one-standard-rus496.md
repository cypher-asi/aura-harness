### Every + makes its section's object through one dialog

##### Added

- The `+` at the end of each list's search row opens a dialog that makes that section's thing, and every one of them is the same dialog (zui-kit's `Modal`): a title, field rows, an error under a field that needs fixing, and Cancel and Create. Esc cancels, Enter goes to the next field and confirms on the last, Ctrl+Enter confirms from anywhere, Tab and the arrows walk the fields and the buttons, and Left and Right cycle a choice. A press on a row focuses it, a click on a button cancels or confirms, and a press off the box cancels.
- NEW PROJECT (PROJECTS' `+`): a folder, starting at the launch folder (`~` is home), or "Browse folders…" to pick one with the folder browser. A path that is no folder says so. Ctrl+N still opens the folder browser on its own.
- NEW AGENT (AGENTS' `+`): a permanent agent's name, checked as the registry checks it, then the new agent opens in the editor (`UiEvent::CreateDefinition`).
- NEW WORKFLOW (WORKFLOWS' `+`): a workflow's name, in place of the question on the input line.
- NEW SECRET (the vault's `+`): the kind, the name, a login's username and the value, shown as dots. A right click on the `+` still opens the vault's menu, whose Add opens NEW SECRET too.

##### Changed

- The channel form, for a new channel and for "Edit channel…", is drawn and driven by the same dialog. Its fields, choices and "New project" folder browser are as before; Tab now also reaches Cancel and Create, and a refused slug or a cloud channel without a project says so under its field.
- Every dialog's text field keeps the app's line editing, pointer selection and Cut/Copy/Paste menu.
- The terminal's zui cell painter can paint into part of a buffer (`zui_look::cells::paint_in`), as the dialogs' bodies are painted inside their frame.
