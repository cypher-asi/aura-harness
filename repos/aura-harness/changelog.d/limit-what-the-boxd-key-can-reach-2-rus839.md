### Design: limit what the boxd key can reach

##### Changed

- `docs/aura-in-the-cloud.md`: settles the open boxd-key risk. boxd's
  keys go no finer than an org, so the cloud hub's machine runs alone,
  isolated, in a boxd org of its own that only the desktops' own key
  reaches, and the hub holds a key minted for it, fenced to the fleet
  org, expiring after 90 days and rotated by a desktop. The hub never
  updates itself; a desktop does. P6a and P6b gain the steps and tests,
  §5 records what boxd offers, the rejected alternatives and what to ask
  boxd for, and decisions C27 to C30 are added.
