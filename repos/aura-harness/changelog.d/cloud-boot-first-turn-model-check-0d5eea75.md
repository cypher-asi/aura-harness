### Cloud launch checks the model at the first turn

##### Changed

- A managed cloud launch no longer runs a model turn: it ends once the VM holds the agent's workspace and has run a command in it, so an expired plan or a model outage can no longer fail a launch or destroy its VM. The agent's first turn on that machine checks model access first ("Checking model access"). When the model can't be reached the turn ends with a `MODEL_ACCESS` error naming the reason (access denied, no credits, usage or rate limit, no model, model call failed, output limit, or no answer in time) and what to do next; the VM is kept and the next turn checks again. Depends on B9 (#1142) and the client-phases follow-up.

##### Removed

- The "Checking VM readiness" launch stage.
