### Repair dependency security checks

Upgrade the AWS SDK and crypto/TLS dependencies, use rustls with system roots, and remove unused dependencies. The patched AWS SDK requires Rust 1.94.1; the repository already pins Rust 1.100.1.
