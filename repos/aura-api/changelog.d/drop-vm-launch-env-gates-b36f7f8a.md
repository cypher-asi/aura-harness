### Cloud VM launches need no allowlist setting

##### Changed

- A cloud VM slot grant (`vm_slot_grants`, written only by an operator) now authorizes an account to launch and wake cloud VMs on both `/v1/cloud/launches` and `/v1/cloud/vms`, with or without a GitHub link. Project write access still does too. A signed-in account without either is still refused, because slot 0 needs no grant.
- Launch refusals say which rule refused ("no cloud VM slot grant ..."), and a missing release now reads "no cloud release has been published yet" instead of suggesting a per-account approval.

##### Removed

- `AURA_API_VM_ACCOUNTS`. aura-api no longer reads it; a slot grant replaces it.
- `AURA_API_CLOUD_RELEASES` is unchanged, but its docs now say that only the cloud hub switch and the runner catalogs read it. VM launches always used the release CI published.
