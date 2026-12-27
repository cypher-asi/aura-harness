getent passwd aura-hub >/dev/null || sudo -n useradd --system --user-group \
    --shell /usr/sbin/nologin --home-dir /var/lib/aura-hub --no-create-home aura-hub
for g in sudo wheel admin; do
    sudo -n gpasswd -d aura-hub "$g" >/dev/null 2>&1 || true
done
sudo -n rm -f /etc/sudoers.d/aura-hub
sudo -n install -d -o aura-hub -g aura-hub -m 0700 /var/lib/aura-hub
install_service aura-hub.service
