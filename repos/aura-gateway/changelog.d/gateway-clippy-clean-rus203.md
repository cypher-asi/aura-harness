### The gateway is clippy clean

##### Changed

- `cargo clippy --workspace --all-targets -- -D warnings` passes in the
  gateway: the 19 warnings in `aura-gateway-proxy` and the 9 in
  `aura-gateway-server` are fixed, and `gateway.yml` now fails on any
  new one. Functions that took eight to sixteen arguments take a named
  request struct instead (`billing::ImageUsage` and `LlmUsage`,
  `storage::SessionEvents` and `NewArtifact`,
  `image_gen::OpenAiImageRequest`, `video_types::VideoTaskRequest`).
  The requests they send are unchanged: no behaviour change.
- The S3 client loads its config with
  `aws_config::defaults(BehaviorVersion::latest())`, which is what the
  deprecated `aws_config::from_env()` it replaces did.
