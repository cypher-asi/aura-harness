### The 500-line file check covers the gateway

##### Changed

- `scripts/check_file_size.sh` no longer skips `gateway/`: the gateway's
  large files are split, so its files are held to the same 500 lines as
  the harness's.
