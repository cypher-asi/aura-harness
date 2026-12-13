### The iPhone app's macOS checks pass, with the zID sign-in tested on a simulator

##### Fixed

- The iPhone UI tests pass on macOS: the demo test tapped "Send" while the keyboard, whose return key is also "Send", was up, and found two buttons. The tests now look only in the app's window.
- The iPhone app trusts Mozilla's TLS roots for zauth and aura-api. Before, its HTTPS client looked for the system's roots where an iPhone has none, so a sign-in on a real phone would have failed with an unknown certificate issuer.

##### Added

- A UI test signs in with zID through the real app on a simulator, against a stub zauth (real OPAQUE) and aura-api that run in the test's own process (`aura-ios-stubs`). It relaunches the app to check the sign-in is read back from the Keychain's `zid-session` item, then signs out and checks the item is gone. A Debug app takes zauth's and aura-api's origins from its launch environment for this; Release builds don't.
