AURA_UNIT
for i in $(seq 1 "${attempts:-60}"); do
    if test -S /var/lib/aura/node.sock && curl -q -fsS --noproxy '*' --max-time 1 http://127.0.0.1:8080/health >/dev/null; then
        systemctl is-active --quiet aura-node.service
        exit 0
    fi
    sleep 1
done
echo 'Aura node did not become healthy' >&2
exit 1
