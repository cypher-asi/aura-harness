### The published cloud image installs git and gh

##### Fixed

- The image `POST /v1/cloud/images` captures from boxd's blank base now installs git (from Ubuntu's archive, only when the base lacks it) and GitHub CLI 2.108.0, whose tarball is checked against its published sha256 before it is installed as `/usr/local/bin/gh`. Static merge queue runners restored from that image refuse a machine without either, so before this an image from a base without them left every such runner failing closed.
- Staging runs `git --version` and `gh --version` before the capture: an image without both working is never published, and the CI publish job fails instead.
