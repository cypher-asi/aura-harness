### Managed VM start cancellation

##### Added

- The `cancel` action requires the account VM name and current reservation generation. It rechecks the provider labels before destroying by immutable instance ID and releases only the matching reservation after confirmed deletion.
