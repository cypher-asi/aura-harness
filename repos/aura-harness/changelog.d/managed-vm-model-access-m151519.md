### Managed VM readiness and workspace setup

##### Fixed

- Managed readiness checks use the selected model. Gate picks a linked ChatGPT or Claude plan; choosing an Aura Gateway model explicitly uses a short-lived grant. Plan failures do not switch to metered inference.
- Failed checks distinguish model access, credit, usage, and node errors without displaying raw provider replies.
- A managed agent can initialize its workspace when its active claim matches the machine and owner.
