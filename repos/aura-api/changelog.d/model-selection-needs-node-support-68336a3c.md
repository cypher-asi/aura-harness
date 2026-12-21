### Refuse a model selection on a node too old for it before changing the VM

A VM whose node build has no model-only claim is now refused before its labels or plan secret are touched, with a message saying the node is too old and the member needs a new VM. Before, the API withdrew the VM's launch plan first, the update then failed with "Could not verify or renew the selected plan", and the VM was left without a plan. Refusals of a model update and of a node claim now log the command's exit status, never its output.
