### Fetches of supplied URLs stay off local and private networks

##### Security

- `web_fetch`, installed tools (their endpoints and their runtime
  providers' base URLs) and attachments sent with a `source_url` now
  resolve the host first and refuse loopback, private, link-local
  (`169.254.169.254` included), carrier-grade NAT, unique-local,
  multicast, unspecified and other non-public addresses, IPv4-mapped
  IPv6 forms included. Before, `web_fetch` only refused literal
  addresses, so a name that resolved to a private address got through,
  and installed tools and attachments had no check at all. The
  connection uses the address that was checked, so a name can't rebind
  between the check and the request, and every redirect is checked
  again.
- Installed tools may still call the node's own `AURA_OS_SERVER_URL`
  (`http://127.0.0.1:19847` on the desktop) wherever it runs.
  `AURA_WEB_FETCH_ALLOW_PRIVATE=1` still lets `web_fetch` read local
  addresses.
