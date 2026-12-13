### The iPhone app can go to TestFlight from GitHub's macOS runners

##### Added

- `platforms/ios/distribute.sh testflight` archives the Release iPhone app, signs it with the team's App Store Connect API key (Xcode's cloud signing, or a given distribution certificate and profile) and uploads it to TestFlight; it stops at once, naming them, when the settings are missing. `distribute.sh unsigned-ipa` builds an unsigned .ipa for a sideloading tool.
- The `iOS TestFlight` workflow runs either by hand on macOS (`.github/ci-workflows/ios-testflight.yml`, installed with `scripts/install-ci-workflows.sh`).
- `docs/ios-device-testing.md`: how to install the app on an iPhone from Linux and sign in with zID (email and password only), and what only the Apple account holder can provide.
- A placeholder app icon (the website's favicon), which App Store Connect needs before it takes an upload.
