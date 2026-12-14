### Verify the existing managed queue runner before reconnecting

##### Fixed

- Managed reconnect skips snapshot creation and waits for production Aura API identity, ownership and live lease verification instead of starting or replacing a runner.
