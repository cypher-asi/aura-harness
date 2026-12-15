//! The shell the jail runs: provisioning (as the node, with `sudo`), the
//! prepare step and the check step (as the build user, in units).

/// Makes the build user and the folders of one repository's checks;
/// `$1` the user, `$2` the jail's root, `$3` the repository's folder in
/// it, `$4` rustup (or empty), then the check tools to copy into `bin/`.
pub(super) const PROVISION: &str = r#"set -eu
user="$1"; root="$2"; ns="$3"; rustup_bin="$4"; shift 4
node="$(id -un)"; node_group="$(id -gn)"
if ! id -u "$user" >/dev/null 2>&1; then
  sudo -n useradd --system --user-group --no-create-home --home-dir "$root" --shell /usr/sbin/nologin "$user" \
    || id -u "$user" >/dev/null 2>&1
fi
for group in $(id -nG "$user"); do
  case "$group" in sudo|admin|wheel|docker|root) echo "$user may not be in group $group" >&2; exit 1;; esac
done
sudo -n install -d -o root -g root -m 0755 "$root" "$root/bin" "$root/checks" "$ns"
sudo -n install -d -o "$user" -g "$user" -m 0755 "$root/rustup" "$ns/work"
sudo -n install -d -o "$node" -g "$node_group" -m 0755 "$ns/source"
if [ -n "$rustup_bin" ] && ! cmp -s "$rustup_bin" "$root/bin/rustup"; then
  sudo -n install -o root -g root -m 0755 "$rustup_bin" "$root/bin/rustup"
fi
for proxy in cargo rustc rustdoc rustfmt cargo-fmt cargo-clippy clippy-driver; do
  [ -L "$root/bin/$proxy" ] || sudo -n ln -sfn rustup "$root/bin/$proxy"
done
if sudo -n -u "$user" -H bash -lc env 2>/dev/null | grep -q 'bxds_'; then
  echo "queue-jail: placeholder seen"
fi
for tool in "$@"; do
  name="$(basename "$tool")"
  if [ -x "$tool" ] && ! cmp -s "$tool" "$root/bin/$name"; then
    sudo -n install -o root -g root -m 0755 "$tool" "$root/bin/$name"
  fi
done
"#;

/// The prepare step, as the build user with network, running nothing of
/// the tree's: the tree's clone at the commit to check, the toolchains
/// installed, each Cargo workspace's crates fetched. It exits non-zero
/// only when the check can't run at all; a workspace whose crates don't
/// fetch is left to fail its check offline, with this step's word in the
/// log.
pub(super) const PREPARE: &str = r#"set -eu
tree="$AURA_TREE"
g() { git -c core.hooksPath=/dev/null -c core.fsmonitor=false -c gc.auto=0 -c maintenance.auto=false -c safe.directory='*' -C "$tree" "$@"; }
if [ ! -d "$tree/.git" ]; then
  rm -rf "$tree"; mkdir -p "$tree"; git init -q "$tree"
  printf '%s\n' "$AURA_SOURCE/objects" > "$tree/.git/objects/info/alternates"
fi
g fetch -q --no-tags --upload-pack="git -c safe.directory='*' upload-pack" "$AURA_SOURCE" "+refs/check/$AURA_KEY/*:refs/check/*"
g checkout -q -f --detach "$AURA_COMMIT"
g clean -fdq
[ "$(g rev-parse HEAD)" = "$AURA_COMMIT" ]
mkdir -p "$CARGO_HOME" "$HOME" "$CARGO_TARGET_DIR"
rm -f "$CARGO_HOME/config" "$CARGO_HOME/config.toml" "$CARGO_HOME/credentials" "$CARGO_HOME/credentials.toml"
if [ "${AURA_JAIL_FRESH:-}" = 1 ]; then
  echo "queue-jail: clearing the build cache's incremental state"
  find "$CARGO_TARGET_DIR" -mindepth 2 -maxdepth 3 -type d -name incremental -prune -exec rm -rf {} +
fi
first=''
for spec in ${AURA_TOOLCHAINS:-}; do
  channel="${spec%%:*}"; rest="${spec#*:}"; components="${rest%%:*}"; targets="${rest#*:}"
  [ -n "$first" ] || first="$channel"
  installed="$(rustup component list --installed --toolchain "$channel" 2>/dev/null || true)"
  missing=0
  [ -n "$installed" ] || missing=1
  for c in $(printf '%s' "$components" | tr ',' ' '); do
    printf '%s\n' "$installed" | grep -q "^$c-" || missing=1
  done
  for t in $(printf '%s' "$targets" | tr ',' ' '); do
    printf '%s\n' "$installed" | grep -qx "rust-std-$t" || missing=1
  done
  if [ "$missing" = 1 ]; then
    set --
    for c in $(printf '%s' "$components" | tr ',' ' '); do set -- "$@" --component "$c"; done
    for t in $(printf '%s' "$targets" | tr ',' ' '); do set -- "$@" --target "$t"; done
    echo "queue-jail: installing toolchain $channel"
    flock -w 900 "$RUSTUP_HOME/.install-lock" rustup toolchain install "$channel" --profile minimal --no-self-update "$@"
  fi
done
cd /
for lock in "$tree"/Cargo.lock "$tree"/*/Cargo.lock "$tree"/*/*/Cargo.lock; do
  [ -f "$lock" ] && [ -f "${lock%.lock}.toml" ] || continue
  RUSTUP_TOOLCHAIN="${first:-stable}" cargo fetch --quiet --manifest-path "${lock%.lock}.toml" \
    && echo "queue-jail: crates of ${lock#"$tree"/} fetched" \
    || echo "queue-jail: cargo fetch failed for ${lock#"$tree"/}; its check runs offline without what it lacks"
done
"#;
