# Type=simple can be activating or restarting immediately after start.
# Keep all three checks inside the conditional so set -e cannot end the
# launch on a transient systemctl status (3).
for i in $(seq 1 "${attempts:-60}"); do
    if node_ready; then exit 0; fi
    sleep 1
done
echo 'Aura node did not become healthy' >&2
# Return fixed status fields only. The journal and environment can carry credentials.
status=$(systemctl show aura-node.service -p ActiveState -p SubState -p Result -p ExecMainStatus -p NRestarts || true)
if printf '%s\n' "$status" | grep -qx 'ExecMainStatus=209'; then
    echo 'systemd could not open standard output. Aura did not start.' >&2
fi
printf '%s\n' "$status" >&2
test -S /var/lib/aura/node.sock || echo 'Claim socket unavailable' >&2
exit 1
