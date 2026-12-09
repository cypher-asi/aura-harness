### A device relay for the phone app

A desktop can now publish what its coordinator is doing through aura-api, and a phone signed in to the same account can read it and leave commands for that desktop.

##### Added

- `GET /v1/devices` lists every state a desktop has published. `PUT` and `DELETE /v1/devices/{device_id}` publish a state or forget the device.
- `GET /v1/devices/{device_id}/commands` lists the commands waiting for a device, oldest id first. `PUT` and `DELETE /v1/devices/{device_id}/commands/{command_id}` leave a command or take one; a repeated `PUT` replaces the command rather than adding another.
- Bodies must be JSON objects: a state up to 512 KiB, a command up to 16 KiB, and at most 64 commands waiting per device.
