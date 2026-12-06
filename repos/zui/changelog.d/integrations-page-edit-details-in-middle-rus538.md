### zui-kit: FormPanel, a form edited in place

##### Added

- `FormPanel` (`zui-kit/src/components/form_panel`): the details of one
  thing edited inside a panel instead of a dialog. Read-only fact rows
  (`Fact`, each in a `FactTone`) sit over the modal's field rows, error
  lines, status line and Cancel and Save. It uses the modal's keys,
  pointer, focus order and validation. Cancel and Save stay disabled and
  do nothing until something has changed (`FormPanelProps::changed`).
  Escape still reports Cancel, so the owner can close the panel.
