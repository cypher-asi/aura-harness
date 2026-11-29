# Changelog

All notable changes to aura-gateway, the model proxy and billing service
for the Aura network (aura-router before it moved into this repo), are
tracked here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### aura-router moves in as aura-gateway

##### Changed

- The service's code and history now live in `gateway/` of
  cypher-asi/aura-harness, renamed aura-gateway: the crates are
  `aura-gateway-{core,auth,proxy,server}` and the binary is
  `aura-gateway`. The live service still deploys from aura-router until
  Render is switched over.
- The gateway builds with Rust 1.90, what the merge queue and cloud
  machines use: its crates declare `rust-version = "1.90"`, the AWS SDK
  crates are pinned to their last releases that support it, and
  `cargo update` keeps to such releases (`.cargo/config.toml`).

##### Fixed

- Kimi K3 requests that replay the reasoning blocks the gateway itself
  returned (signature `moonshot`) are accepted again on Fireworks, so a
  conversation can continue after a thinking turn. Other reasoning
  blocks are still refused. (aura-router PR #23.)
