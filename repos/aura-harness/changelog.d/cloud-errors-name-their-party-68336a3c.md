### Cloud errors say who stopped the request

##### Fixed

- A cloud failure now opens with its stage and who stopped it, such as "Cloud model selection failed on the node:", then the cause, what to do and the request id. Before, a refusal by the node or the Aura API was shown as "boxd sign-in failed: Managed model access paused", though boxd had refused nothing.
- A cloud machine whose node is too old for model selection now says "This machine needs replacing: start this member on a new VM."
- A claim that failed because the node's command failed says so, with its exit status, instead of "answered its claim with a `receipt` other than the launch expected".
- When the Aura API does not answer, or answers without a reason, the message names the Aura API. Before it read "boxd ... failed".
