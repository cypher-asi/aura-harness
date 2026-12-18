### Launch wire: first-turn model failures name their reason

##### Added

- `aura-launch` gains `messages::model_access_failed(ModelAccessReason)`, the `MODEL_ACCESS` failure the client's first-turn check reports: phase `first_turn`, the reason in the message, next `sign_in` for a denial and `retry` otherwise. Additive; the wire and its codes are unchanged.
