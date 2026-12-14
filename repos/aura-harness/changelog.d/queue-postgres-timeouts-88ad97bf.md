### Linux queue checks reach Postgres without a published port

##### Fixed

- Live database tests on Linux connect through a password-protected Unix socket in a private temporary directory. Non-Linux runners and engines that reject the bind mount still use a published loopback port.
