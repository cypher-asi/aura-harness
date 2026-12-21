### Old cloud machines say their node is too old to select a model

##### Fixed

- A member on a cloud machine whose node is older than model selection now stops with "The node on this VM is too old to select a model. Start this member on a new VM." and keeps its plan and files. Before, it stopped with "Could not verify or renew the selected plan for this VM", and the attempt removed the machine's plan.
