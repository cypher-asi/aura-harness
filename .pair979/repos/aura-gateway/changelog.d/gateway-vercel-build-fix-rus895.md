### Vercel deploys build again

##### Fixed

- Every gateway deploy on Vercel failed: in about 4 s without a
  framework setting, and after compiling once `vercel.json` set
  `"framework": null`, because Vercel's Rust builder crashes on a
  `.cargo/config.toml` that has no `[build]` table ("Cannot read
  properties of undefined (reading 'target')"). The file is gone; the
  workspace uses `resolver = "3"`, which keeps `cargo update` to
  releases the crates' rust-version supports, as the file did.
