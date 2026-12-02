### Vault entries for cloud machines

##### Added

- A vault entry set to host-bound cloud delivery (VAULT screen, Cloud delivery › Host-bound…) now reaches the cloud machines of the agents its access allows (`docs/render-network-and-vault.md`, phase C1). Each machine holds only a boxd placeholder, exported under the entry's variable to the commands its agent runs; boxd puts the real value into requests to the entry's hosts, in headers only. A rotation reaches running machines on their next request, a deleted entry's secret is removed, and an entry whose delivery or removal fails shows a failed dot until a retry succeeds. Every read for a machine is audited as `deliver`, every removal as `undeliver`.
