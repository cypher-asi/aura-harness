### A cloud hub's members get a gateway-only token, never a ZID token

##### Security

- A cloud hub hands each turn on a member machine a model-gateway token
  from aura-api for that agent instead of a ZID token
  (`docs/cloud-isolation.md` I7). A desktop's hub still sends its ZID
  token until the model gateway takes the new ones.
