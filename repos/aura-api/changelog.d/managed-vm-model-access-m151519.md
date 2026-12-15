### Managed VM model access

##### Fixed

- Managed VMs can use the selected ChatGPT or Claude plan through a private, provider-bound Boxd placeholder. The API attaches it only to the fresh allocation and removes it during rollback or teardown.
- Authenticated owners can renew plan access or request a 15-minute Aura Gateway grant for a running VM. Requests must match its agent and reservation generation.
