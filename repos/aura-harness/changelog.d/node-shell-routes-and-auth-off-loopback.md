### The node serves no shell beyond loopback, and always checks tokens there

##### Security

- `/ws/terminal` (a shell on the machine) and `/ws/preview/tcp/{port}`
  (a tunnel to its loopback ports) are now behind the `local-shell`
  cargo feature, on by default for `aura`, `aura-cli` and `aura-node`.
  `aura` built with `--no-default-features`, as
  `scripts/build-cloud-binary.sh` builds it for cloud machines, has
  neither. Where they are built in, the node mounts them only when it
  listens on loopback and is not a cloud node; elsewhere they answer
  `404`. Before, any node, hosted ones included, gave a shell to anyone
  holding its bearer token.
- A node listening beyond loopback (`AURA_LISTEN_ADDR=0.0.0.0:...`)
  always requires its bearer token, whatever `AURA_NODE_REQUIRE_AUTH`
  says, and takes that token from `AURA_NODE_AUTH_TOKEN` only: without
  it, the node refuses to start. It no longer mints a token, prints it to
  its log or reads `$AURA_DATA_DIR/auth_token` there. A loopback node
  works as before. A cloud node (`AURA_CLOUD_NODE=1`) still needs no
  token of its own: it takes only its hub's claim tokens, and no longer
  writes an unused `auth_token` file.
- `AURA_SWARM_INTERNAL_TOKEN` opens `POST /v1/processes/{id}/trigger`
  alone, the call the swarm cron service makes. It used to be accepted on
  every protected route, a shell included.
