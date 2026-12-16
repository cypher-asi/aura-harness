### Account VM authorization

##### Changed

- Operators can authorize account VM launch, wake and model requests without a GitHub link or fleet slots by setting `AURA_API_VM_ACCOUNTS` to a JSON array of exact verified ZID subjects. This grants paid VM access, not repository or legacy fleet access. Unset or empty lists keep the existing project-writer policy. Fresh sign-in and the one-VM reservation remain required.
- The VM API distinguishes authorization, release, reservation and startup failures without exposing provider responses.
