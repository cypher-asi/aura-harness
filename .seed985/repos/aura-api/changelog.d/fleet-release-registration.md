### Register a private fleet build once

##### Added

- With both static fleet catalogs unset, the API can resolve the build pinned by enabled database grants from private Blob storage. Server-side registration checks both executable digests and the private build holder. No client can register a build or grant capacity.
