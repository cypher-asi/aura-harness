user=$(id -un)
home=$(getent passwd "$user" | cut -d: -f6)
case "$user" in ''|*[!A-Za-z0-9_.-]*) exit 1;; esac
case "$home" in *[!A-Za-z0-9_./-]*) exit 1;; /*) ;; *) exit 1;; esac
install_node() {
    install_service aura-node.service
    sudo -n systemctl --quiet enable aura-node.service
    sudo -n systemctl start aura-node.service
}
install_node <<AURA_UNIT
