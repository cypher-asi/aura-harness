### Stop and move an existing channel member

##### Changed

- Stop is a request to interrupt work and keep the member stopped, not an instruction to restart its assignment. An unreachable machine cannot confirm a stop.
- Coordinators can request an explicit move between local and cloud placement without creating a replacement member.
