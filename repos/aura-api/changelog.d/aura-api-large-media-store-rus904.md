### Generated media kept in Blob as parts, for clips of tens of MB

##### Added

- New `/v1/media/{media_id}/{name}` routes keep a user's generated
  video, sound, images and glTF models in the private Blob store, up to
  256 MiB each. A file goes up and comes back as parts of 4 MiB with a
  manifest written last, because Vercel Functions take and return at
  most 4.5 MB a request. The uploads routes cap a file at 4 MiB, so an
  8 MB clip could not be kept before. Complete media never changes, and
  one user can't reach another's. Needs a deploy, and no new setting:
  the routes use the existing `BLOB_READ_WRITE_TOKEN`.
