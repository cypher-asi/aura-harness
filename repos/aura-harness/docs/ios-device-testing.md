# The iPhone app on a real iPhone

How to put AURA's phone app (`platforms/ios`, [the phone app](native-app.md))
on your own iPhone and sign in with ZID against the real zauth
(`https://zauth.zero.tech`) and aura-api (`https://api.aura.ai`), from
Linux, with no Mac. In short: GitHub's macOS runners build, sign and upload
the app to TestFlight, and you install it from the TestFlight app. Only you
can provide the Apple account and its API key; everything else is in the
repo.

## What the repo has

| Piece | State |
|---|---|
| Bundle id | `ai.aura.mobile` (`platforms/ios/Aura.xcconfig`). The repository variable `AURA_IOS_BUNDLE_ID` overrides it for TestFlight. |
| Version | 0.1.0. The build number is set per upload (`run_number.run_attempt` in CI). |
| Apple team | None in the repo. You pass the team id as a secret. |
| Code signing | Automatic, with no team. `native-ios.yml` builds the Debug app unsigned and runs the UI tests on a simulator. |
| App icon | A placeholder (`Aura/Assets.xcassets`, drawn from `platforms/ios/icon.svg`, the website's favicon). App Store Connect refuses an upload without one. |
| Signing and upload | `platforms/ios/distribute.sh testflight`, run by `.github/ci-workflows/ios-testflight.yml` (install it, step 6). |
| Unsigned .ipa | `distribute.sh unsigned-ipa`, the same workflow's `unsigned-ipa` choice, which keeps it as a 14-day artifact. |

The Release build always signs in at `https://zauth.zero.tech` and calls
`https://api.aura.ai` (`AURA_API_URL` in `Aura.xcconfig` empty). Only a
Debug build started by Xcode or XCTest takes other origins from its launch
environment. The session is kept in the Keychain, service `ai.aura.mobile`,
account `zid-session`.

## Who can sign in

ZID **email and password** only. The app runs zauth's OPAQUE login
(`/v1/auth/login/email/init` and `/finish`), as `aura login` on the desktop
does, so the password never leaves the phone. There is no wallet, passkey
or social sign-in in the app. A ZID identity made with a wallet alone can't
sign in until it has an email and password. A wrong email or password shows
"That email and password were not accepted."

After you sign in, the app lists the desktops signed in to the **same ZID
identity** that share their channels. With none, it says "No desktop is
sharing yet". To have one, on your computer:

1. Open the AURA desktop app and sign in with the same ZID email and
   password (Settings › Account › Sign in).
2. In Settings › Account, under **Phone link**, turn on **Share with my
   phone**.

The switch takes effect at once, with no restart, and the app remembers
it. It's off until you turn it on, because it sends your channels' recent
chat to aura-api. Turning it off takes the desktop off the phone's list.
In the terminal it's the same: `/settings account`. For dev and CI,
`AURA_PHONE_LINK=1` (or `0`) decides how each start begins instead of
the saved choice.

## What only you can provide

| What | Where it comes from | Becomes |
|---|---|---|
| A paid Apple Developer Program membership ($99 a year): the company's, or your own | developer.apple.com/programs. You're an Admin or the Account Holder. | the team |
| Team id (10 characters) | developer.apple.com > Account > Membership details | secret `APPLE_TEAM_ID` |
| App Store Connect API key, access **Admin** (cloud signing creates the distribution certificate, which needs Admin) | App Store Connect > Users and Access > Integrations > App Store Connect API > Team Keys > Generate. The `.p8` downloads only once. | secret `APP_STORE_CONNECT_KEY_P8` (the file's text, or its base64) |
| The key's Key ID and the Issuer ID | the same page | secrets `APP_STORE_CONNECT_KEY_ID`, `APP_STORE_CONNECT_ISSUER_ID` |
| The app's record in App Store Connect | step 3 | nothing to copy |
| A GitHub token with the `workflow` scope, to install the workflow | `gh auth refresh -s workflow` | step 6 |
| Your answer to the export-compliance question, per build | App Store Connect > TestFlight | see Decisions |

TestFlight doesn't need your **device UDID**, a **certificate** or a
**provisioning profile**: Xcode's cloud signing makes them from the API key.
You need a certificate and profile only for the manual fallback below.

## Steps

1. **Join the Apple Developer Program**, or use the company's team as an
   Admin. An organization enrollment needs a D-U-N-S number and takes days;
   an individual one is quicker.
2. **Register the bundle id.** Go to developer.apple.com > Certificates,
   Identifiers & Profiles > Identifiers > + > App IDs > App, choose
   Explicit and enter `ai.aura.mobile`. The app needs no capabilities. If
   another team already has the id, pick your own (say
   `com.yourname.aura`) and set it as the repository variable
   `AURA_IOS_BUNDLE_ID` (Settings > Secrets and variables > Actions >
   Variables).
3. **Create the app in App Store Connect.** Go to Apps > + > New App,
   choose iOS and that bundle id, and enter any SKU. The App Store name
   must be unique, so if "AURA" is taken use something like "AURA Phone".
   The home screen shows "AURA" either way.
4. **Make the API key** (Admin access) and note its Key ID and the Issuer
   ID. Get the team id from Membership details.
5. **Set the secrets** on the repository (in the web UI or with `gh`):

   ```sh
   gh secret set APPLE_TEAM_ID                 -R cypher-asi/aura-harness   # paste it
   gh secret set APP_STORE_CONNECT_KEY_ID      -R cypher-asi/aura-harness
   gh secret set APP_STORE_CONNECT_ISSUER_ID   -R cypher-asi/aura-harness
   gh secret set APP_STORE_CONNECT_KEY_P8      -R cypher-asi/aura-harness < AuthKey_XXXXXXXXXX.p8
   ```

6. **Install the workflow.** Agents can't write `.github/workflows/`, so it
   waits in `.github/ci-workflows/ios-testflight.yml`. From your checkout,
   run `bash scripts/install-ci-workflows.sh`. It opens a PR, and the
   merge queue lands it.
7. **Run it.** Open Actions > iOS TestFlight > Run workflow > `testflight`,
   or run:

   ```sh
   gh workflow run ios-testflight.yml -R cypher-asi/aura-harness -f upload=testflight
   ```

   The first step checks the secrets and stops at once, naming any that are
   missing. Then it builds the Rust library and the Release app (about
   30 to 60 minutes the first time), signs it and uploads it.
8. **Let the build through.** In App Store Connect, go to the app >
   TestFlight. The build shows after processing (5 to 30 minutes). If it
   says "Missing Compliance", choose Manage and answer the encryption
   questions. Then, under Internal Testing, make a group and add yourself.
   Internal testers are App Store Connect users of the team (up to 100),
   and their builds skip Beta App Review.
9. **Install on the iPhone.** Get TestFlight from the App Store and sign in
   with the Apple ID of your App Store Connect user. Open the invitation
   email, or find AURA in TestFlight, and tap Install. iOS 16 or newer is
   required. A TestFlight build lasts 90 days.
10. **Sign in.** Open AURA and enter your ZID email and password. You should
    see your desktops, or "No desktop is sharing yet".
11. **Check the Keychain.** Swipe AURA away and open it again. It should
    still be signed in, because it read the session back from `zid-session`.
    Sign out revokes the session at zauth and deletes the item.

For each new build, run step 7 again. TestFlight offers the update.

## If cloud signing is refused: your own certificate

If the export step fails on signing (for example "Cloud signing permission
error" with a key below Admin, or an account that can't use cloud-managed
certificates), give the workflow an Apple Distribution certificate and an
App Store profile instead. Both can be made on Linux with OpenSSL:

```sh
openssl genrsa -out dist.key 2048
openssl req -new -key dist.key -out dist.csr -subj "/emailAddress=you@example.com/CN=Your Name/C=US"
# developer.apple.com > Certificates > + > Apple Distribution: upload dist.csr, download distribution.cer
openssl x509 -inform der -in distribution.cer -out distribution.pem
openssl pkcs12 -export -legacy -inkey dist.key -in distribution.pem -out distribution.p12 -passout pass:CHOOSE_ONE
# (OpenSSL 1.1 has no -legacy: leave it out.)
# Profiles > + > App Store Connect > the app id > that certificate: download the .mobileprovision
base64 -w0 distribution.p12 | gh secret set IOS_DISTRIBUTION_P12 -R cypher-asi/aura-harness
gh secret set IOS_DISTRIBUTION_P12_PASSWORD -R cypher-asi/aura-harness   # CHOOSE_ONE
base64 -w0 AURA_App_Store.mobileprovision | gh secret set IOS_PROVISIONING_PROFILE -R cypher-asi/aura-harness
```

With all three set, `distribute.sh` imports the certificate into a keychain
of the run's own (deleted afterwards) and signs manually. It still uploads
with the API key. Keep `dist.key` private. A team can have only a few
distribution certificates.

## Without a paid account: an unsigned .ipa

Run the workflow with `unsigned-ipa`
(`gh workflow run ios-testflight.yml -f upload=unsigned-ipa`) and download
the `Aura-unsigned-ipa` artifact. A sideloading tool can sign it with a free
Apple ID and install it over USB. Sideloadly and AltStore run on Windows
and macOS; on Linux there are only unofficial ports. Apps signed with a free
Apple ID stop opening after 7 days. This route isn't tested here, and
TestFlight is the one to use.

An **ad hoc** build (your UDID registered in the team, then `ideviceinstaller`
from libimobiledevice on Linux over USB) is possible too, but nothing builds
it yet. TestFlight needs no UDID, so it's simpler.

## When it fails

| Message | What to do |
|---|---|
| `TestFlight needs these settings, and they are missing:` | Set the secrets it names (step 5). |
| "No suitable application records were found" | Step 3 isn't done, or the bundle id differs from the app record's. Set `AURA_IOS_BUNDLE_ID`. |
| "Cloud signing permission error", "No signing certificate" | Make the key Admin, or use your own certificate (above). |
| "The bundle version must be higher" | Run the workflow again: each run has a new build number. |
| "Missing Compliance" in TestFlight | Answer it (step 8). |
| On the phone: "That email and password were not accepted." | Wrong email or password, or an identity with no email and password. |
| On the phone: "No desktop is sharing yet" | In the desktop app, signed in to the same ZID, open Settings › Account and turn on Share with my phone. |

The workflow's first run is also the first Release build of the iPhone app.
CI builds only Debug, so a Release-only build failure shows up here first,
and the log says what failed.

## The icon

`Aura/Assets.xcassets/AppIcon.appiconset/icon-1024.png` is a placeholder,
the website's favicon redrawn at 1024 points with no transparency (App Store
Connect refuses an icon with an alpha channel). To redraw it:

```sh
cd platforms/ios
convert -background '#181818' icon.svg -resize 1024x1024 -alpha remove -alpha off \
  PNG24:Aura/Assets.xcassets/AppIcon.appiconset/icon-1024.png
```

## Decisions

- **TestFlight from GitHub's macOS runners is the route.** It needs no Mac,
  UDID or certificate, installs over the air, and is how the app would ship.
  Ad hoc and sideloading are fallbacks.
- **Cloud signing first, manual signing optional.** With an Admin API key,
  Xcode signs with a cloud-managed distribution certificate, so no private
  key sits in GitHub. The `.p12` path is there in case your account can't
  use cloud signing.
- **The archive is built unsigned and signed at export.** No development
  certificate is made on each run.
- **`ITSAppUsesNonExemptEncryption` is left out of `Info.plist`.** The app
  carries its own TLS (rustls) and OPAQUE, so the export-compliance answer
  is the company's call, made in App Store Connect per build. Once it's
  decided, add the key to `Aura/Info.plist` and the question goes away.
- **The workflow runs only by hand.** An upload on every push to main would
  use up build numbers and TestFlight processing for builds nobody installs.
- **The desktop's phone link is off by default.** It shares your channels'
  recent chat with aura-api, in the clear until the per-org data key
  exists, so the user turns it on (Settings › Account › Share with my
  phone). The choice is kept in the data directory (`phone-link`).
  `AURA_PHONE_LINK` stays as an override of how a start begins, for dev
  and CI.
