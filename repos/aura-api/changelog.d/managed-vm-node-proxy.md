### Managed VM startup configures the node proxy

##### Fixed

- Restored agent VMs now route HTTPS to the authenticated node on port 8080
  without an inherited browser challenge that can return HTTP 503 to the
  readiness task. If either proxy setting fails, startup rolls back before
  returning the VM.
