### Agents pick their own model

##### Added

- Agents can see and change their own model with two new tools. `list_models` shows the model the agent's next turn runs on, why (its own selection, one it inherits, or the default), and the picker's choices with whether each is available to it now. `select_model` pins one of them for the agent's next turns, or with `default` drops its own selection to follow the default again. Both act only on the calling agent, never the chat on screen, and work for cloud agents through their hub, where local models are refused.
