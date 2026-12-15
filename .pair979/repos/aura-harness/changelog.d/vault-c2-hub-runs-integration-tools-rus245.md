### Cloud agents get integration tools, run on the hub (C2, part 2)

##### Added

- Cloud agents can use integration tools (Runpod first). Each turn's run request lists the tools of the connected integrations that run for cloud agents (`CloudTools::OnHub`) and whose Access allows the agent, minus any its permanent agent turns off. The hub runs each call the machine sends with the key it keeps, so the key never reaches the machine. Calls run only for the machine's own agent, as placed by the user signed in here. Arguments are capped at 64 KiB, results at 256 KiB, and an agent may have 8 calls running at once. Render Network's tools stay local until R4.
- Vault audit: a cloud agent's use of an integration key is recorded as coming from its cloud machine, and counted apart from local uses. Refusals by an integration's Access setting, and calls to integrations that don't run for cloud agents, are now audited as `deny` too.
