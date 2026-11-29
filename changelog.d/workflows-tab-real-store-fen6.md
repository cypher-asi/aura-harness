### WORKFLOWS lists the real workflows

##### Changed

- The WORKFLOWS tab lists the workflows the store holds and acts on
  them through the store: new, rename, duplicate, enable or disable, run
  now and delete each go to it, and the list it sends back after each
  change, and after each run ends, is what the tab shows. A refused
  request says why. A new workflow is highlighted once listed, and a
  row shows its run as running until it ends.

##### Removed

- The in-memory list the tab was built against, and the
  `UiEvent::Workflow`, `UiCommand::SetWorkflows`,
  `UiCommand::WorkflowNotice` and `WorkflowAction` it used.
