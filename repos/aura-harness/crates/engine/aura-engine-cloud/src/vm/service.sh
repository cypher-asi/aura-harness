# Callers supply a fixed unit, never a request or a credential. Do not
# replace an active service's configuration underneath its current owner.
set -eu
[ -d /run/systemd/system ] || { echo 'Aura requires systemd' >&2; exit 1; }
install_service() (
    name=$1
    path=/etc/systemd/system/$name
    unit=$(mktemp)
    trap 'rm -f "$unit"' EXIT
    cat > "$unit"
    if ! cmp -s "$unit" "$path"; then
        if systemctl is-active --quiet "$name"; then
            echo 'Stop the previous Aura service before changing its role' >&2
            exit 1
        fi
        sudo -n install -m 0644 "$unit" "$path"
    fi
    sudo -n systemctl daemon-reload
    sudo -n systemctl --quiet enable "$name"
    sudo -n systemctl start "$name"
    systemctl is-active --quiet "$name"
)
