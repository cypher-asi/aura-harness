### Notes sync through aura-api

aura-api now keeps each user's synced Notes: the desktop app's Notes sync reads and writes them here with the user's zID sign-in, instead of through textcat's cloud. Note records are in aura-db and their contents in the private Vercel Blob store the uploads use.

##### Added

- `GET` and `POST /v1/notes/libraries`: the caller's synced folders, and the one with a given name, made when there is none.
- `GET /v1/notes/libraries/{library_id}/changes?since=&limit=`: the files written after a commit number, oldest first, deletions included.
- `POST /v1/notes/libraries/{library_id}/commit`: up to 200 changes, all or nothing, each over the version the device last saw; a stale one answers `conflict` with what the library holds, unsent contents `missing_object`.
- `POST /v1/notes/objects/missing`, and `PUT` and `GET /v1/notes/objects/{sha256}`: note contents, named by their SHA-256, at most the host's file limit (4 MiB on Vercel), 512 MiB per user (`QUOTA_EXCEEDED`). Contents no note uses any more are removed from Blob an hour after they were last touched.
- Errors `INVALID_REQUEST` (400), `HASH_MISMATCH` (400), `TOO_LARGE` (413), `QUOTA_EXCEEDED` (413) and `NOTES_UNAVAILABLE` (503, no Blob store). Another user's library or contents is 404.

##### Changed

- Uploads still never overwrite an object in Blob; note contents, named by their hash, may, so a retried `PUT` succeeds.
