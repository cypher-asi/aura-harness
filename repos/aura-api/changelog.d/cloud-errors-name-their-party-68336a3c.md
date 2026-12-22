### Cloud refusals say who refused and why

A refused model selection now says which step stopped it and whose it was: boxd for a call of its that failed, the node for a command that failed or acknowledged something else, the API for a check of its own. Before, seventeen different causes shared "Could not verify or renew the selected plan". A claim whose command failed now says the command exited with its status, instead of reporting a `receipt` that differs. Every launch failure carries a `party` field, and refusals log it.
