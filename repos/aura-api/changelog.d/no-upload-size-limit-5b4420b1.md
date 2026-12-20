### File uploads have no size limit

A file attached in a chat can now be kept at aura-api whatever its size, as parts of at most 4 MiB and a manifest. One request used to carry the whole file, so a file over 10 MiB (4 MiB on Vercel) stayed on the user's computer.

##### Added

- `PUT` and `GET /v1/uploads/{upload_id}/{name}/parts/{part}` keep and return one part of a file: 1 byte to 4 MiB, numbered from 0. A part can be sent again until the upload is complete.
- `PUT` and `GET /v1/uploads/{upload_id}/{name}/manifest` complete an upload with the whole file's size and SHA-256, and return them with the size and number of its parts. After that, another part or manifest is refused with 409 `UPLOAD_COMPLETE`.
- There is no cap on a file's total size or number of parts, and no per-user quota.

##### Changed

- `DELETE /v1/uploads/{upload_id}/{name}` also deletes the file's manifest and the parts it names. Parts sent without a manifest can't be listed, so they stay in the store.
- `PUT /v1/uploads/{upload_id}/{name}` is unchanged: its 10 MiB (4 MiB on Vercel) is now the size of one request, not of a file.
