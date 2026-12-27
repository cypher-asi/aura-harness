sudo -n systemctl --quiet enable aura-hub.service &&
sudo -n systemctl restart aura-hub.service &&
systemctl is-active --quiet aura-hub.service
