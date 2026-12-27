systemctl is-active --quiet aura-node.service &&
    test -S /var/lib/aura/node.sock &&
    curl -q -fsS --noproxy '*' --max-time 1 http://127.0.0.1:8080/health >/dev/null
