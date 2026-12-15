### Cloud agents starting together no longer fail uploading Aura

##### Fixed

- Starting several cloud agents at once, as a channel's members do,
  failed every one of them after three minutes, launch after launch,
  with `boxd UploadFileStream failed (Cancelled): Timeout expired`. A
  new machine gets this computer's Aura build before its first claim
  when its project snapshot was made with another build, as it is after
  each launch of a new Aura, which rebuilds the cloud binary. That build
  is 126 MB, every new machine uploaded it at once over the same link,
  and each upload had three minutes whatever its size, so they all ran
  out of time together. The build now goes gzipped (53 MB) to two
  machines at a time: the other starts show that they wait their turn,
  and the ones uploading show the bytes sent. Every upload's limit also
  grows with its size now.
