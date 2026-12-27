# Compatibility for an installed runner whose Git checks predate the image
# alias. Only the signed, pinned stage route calls this, never a follower.
# All paths are fixed. Neither request value is evaluated as shell input.
set -eu
PATH=/usr/bin:/bin
export PATH
IFS= read -r origin
IFS= read -r target
parent=/var/lib/aura-workspaces
current=$parent/current
public=/workspace
repo=$current/queue/repo
exec 9<"$parent"
flock -n 9
test "$(readlink "$public")" = "$current"
test "$(realpath -e "$repo/.git")" = "$repo/.git"
test -d "$repo/.git"
test "$(git -C "$repo" rev-parse --path-format=absolute --git-common-dir)" = "$repo/.git"
test "$(git -C "$repo" rev-parse --show-toplevel)" = "$repo"
test "$(git -C "$repo" config --local --no-includes --get-all remote.origin.url)" = "$origin"
test "$(git -C "$repo" config --local --no-includes --get-all aura.target)" = "$target"
test "$(git -C "$repo" symbolic-ref HEAD)" = "refs/heads/$target"
head=$(git -C "$repo" rev-parse --verify 'HEAD^{commit}')
upstream=$(git -C "$repo" rev-parse --verify "refs/remotes/origin/$target^{commit}")
test "$head" = "$upstream"
# Only a pristine runner layout is eligible. Never migrate a working queue,
# a seed workspace, a clone in progress or a machine with saved runner state.
test "$(find "$current" -mindepth 1 -maxdepth 1 -printf '%f/')" = 'queue/'
test "$(find "$current/queue" -mindepth 1 -maxdepth 1 -printf '%f/')" = 'repo/'
for path in "$repo/.git/aura" "$repo/.git/worktrees" /var/lib/aura/merge-queue-runner.json; do
  test ! -e "$path" && test ! -L "$path" || exit 1
done
# One atomic filesystem operation. Never copy, remove or rebuild the clone.
# An older system without atomic exchange support leaves the alias alone.
before=$(stat -Lc '%d:%i' "$repo/.git")
if test -x /usr/bin/exch; then
  sudo -n /usr/bin/exch /workspace /var/lib/aura-workspaces/current
else
  # Ubuntu 24.04 predates exch and mv --exchange. Use the same Linux
  # primitive via glibc, isolated from site packages, cwd and user input.
  sudo -n /usr/bin/python3 -I -S - <<'PYTHON'
import ctypes
exchange = ctypes.CDLL("libc.so.6").renameat2
# AT_FDCWD, RENAME_EXCHANGE. Absolute image paths only.
if exchange(-100, b"/workspace", -100, b"/var/lib/aura-workspaces/current", 2):
    raise SystemExit(1)
PYTHON
fi
test ! -L "$public"
test "$(readlink "$current")" = "$current"
ln -sfnT "$public" "$current"
test "$(stat -Lc '%d:%i' "$public/queue/repo/.git")" = "$before"
test "$(git -C "$public/queue/repo" rev-parse --path-format=absolute --git-common-dir)" = "$public/queue/repo/.git"
printf 'ready\n'
