### Responses preserves optional tool arguments

##### Fixed

- OpenAI Responses requests explicitly disable implicit strict normalization for all forwarded function tools, keeping optional and mutually exclusive arguments compatible with their original schemas.
