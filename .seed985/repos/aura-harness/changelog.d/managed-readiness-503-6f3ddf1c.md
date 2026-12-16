### Managed VM readiness distinguishes HTTP 503 replies

Managed VM readiness now distinguishes an empty HTTP 503 on process creation from a reply matching the node's missing process store error or an unknown response. It reports fixed hints only, within the existing 4 KiB and 10-second limits. A failed create still blocks publication and triggers slot teardown.

On a disposable loopback cloud node, the disabled readiness POST returned an empty 503 before `aura node claim --stdin`, then 201 after claim; deletion returned 200. A proxy can also return an empty 503, so this does not establish the production cause or justify retrying a create. No live bootstrap or model execution was tested.
