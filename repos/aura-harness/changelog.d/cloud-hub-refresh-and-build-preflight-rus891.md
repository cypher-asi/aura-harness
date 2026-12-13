### Your cloud hub stays current

##### Changed

- Moving a coordinator to the cloud while your cloud hub runs asks
  aura-api, quietly, to refresh it: its boxd key is rotated before it
  runs out and a newer hub build is installed. `aura cloud activate` does
  the same for a hub that runs.
- When Aura's cloud hub build isn't published yet, the switch says so and
  nothing is made.
