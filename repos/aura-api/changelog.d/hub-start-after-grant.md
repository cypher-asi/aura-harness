### Cloud hub activation

##### Fixed

- Fresh hubs start after the restored build passes its checks and saves its key and grant. The API uses the shared installer even when an older snapshot would start the service during setup.
- VM allocation and identity checks share one implementation. Coordinator, agent and runner nodes verify the same release and wait for systemd, the claim socket and HTTP health. A temporary inactive status during startup can recover.
- Cleanup skips plan secrets that the launch never tried to install. A later request can finish an interrupted cleanup after the previous lease expires.
- The node and hub write to the system journal so a fresh machine can start without a log directory. This prevents systemd exit 209 before Aura runs.
