### Cloud members no longer wait for a free slot

##### Changed

- Placing another member on cloud makes it a machine of its own: the Aura API no longer limits a user to one cloud VM, so the launch is not refused with "No free cloud VM slot" while another member's machine sleeps. The app now accepts the API's machine names past `-63` (any ordinal up to 32767) for the account it signed in as. The cloud-boot and member-placement docs describe the new rule.
