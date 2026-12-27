user=$(id -un)
home=$(getent passwd "$user" | cut -d: -f6)
case "$user" in ''|*[!A-Za-z0-9_.-]*) exit 1;; esac
case "$home" in *[!A-Za-z0-9_./-]*) exit 1;; /*) ;; *) exit 1;; esac
install_service aura-node.service <<AURA_UNIT
