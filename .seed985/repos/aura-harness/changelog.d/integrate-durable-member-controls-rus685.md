### Stop and move an existing channel member

##### Changed

- Stop interrupts the member's work and blocks stale starts. An unreachable machine cannot confirm a stop.
- Coordinators can request local or cloud placement for an existing member without creating a replacement. A successful move updates that member's saved routing.
