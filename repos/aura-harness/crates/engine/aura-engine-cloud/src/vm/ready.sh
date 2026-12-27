# Type=simple can be activating or restarting immediately after start.
# Keep all three checks inside the conditional so set -e cannot end the
# launch on a transient systemctl status (3).
for i in $(seq 1 "${attempts:-60}"); do
    if node_ready; then exit 0; fi
    sleep 1
done
echo 'Aura node did not become healthy' >&2
# Return fixed status fields only. The journal and environment can carry credentials.
systemctl show aura-node.service -p ActiveState -p SubState -p Result -p ExecMainStatus -p NRestarts >&2 || true
test -S /var/lib/aura/node.sock || echo 'Claim socket unavailable' >&2
exit 1
