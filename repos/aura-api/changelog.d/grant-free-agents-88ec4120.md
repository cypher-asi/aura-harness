### Legacy fleet bootstrap uses the account VM

##### Changed

- Legacy `bootstrap` validates the requested name but returns the actual account VM name. It uses the same writer check, atomic slot and verified snapshot as `/v1/cloud/vms`; static agent slots and `ensure` cannot provision agents.
