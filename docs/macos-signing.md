# Signing and notarizing the macOS app

The release workflow signs openDJ.app with a Developer ID certificate and has
Apple notarize it, so the app opens with a double-click on any Mac. It does
this only when the five repository secrets below are set; without them the
app is ad-hoc signed as before.

## One-time setup

1. **Create the certificate.** On your Mac, open Xcode → Settings → Accounts,
   select your Apple ID, click *Manage Certificates…*, then **+** →
   *Developer ID Application*. (Only the Account Holder of the team can create
   one.)
2. **Export it as a .p12.** Open Keychain Access → *My Certificates*, find
   "Developer ID Application: <your name> (<TEAM ID>)", right-click →
   *Export…*, save as `opendj.p12` and choose a password.
3. **Encode it for GitHub:**

   ```sh
   base64 -i opendj.p12 | pbcopy
   ```

4. **Make an app-specific password** at <https://account.apple.com> →
   Sign-In and Security → App-Specific Passwords. Name it "openDJ notarize".
5. **Find your Team ID** at <https://developer.apple.com/account> →
   Membership details (10 characters, e.g. `AB12CD34EF`).
6. **Add the secrets** in GitHub → the repository → Settings → Secrets and
   variables → Actions → *New repository secret*:

   | Secret | Value |
   | --- | --- |
   | `MACOS_CERTIFICATE` | the base64 text from step 3 |
   | `MACOS_CERTIFICATE_PASSWORD` | the .p12 password from step 2 |
   | `APPLE_ID` | your Apple ID email |
   | `APPLE_APP_PASSWORD` | the app-specific password from step 4 |
   | `APPLE_TEAM_ID` | the Team ID from step 5 |

Then delete `opendj.p12` from your Mac (the certificate stays in Keychain).

## Checking it

Run the Release workflow by hand (Actions → Release → *Run workflow*), download
the `release-macos` artifact and check it on your Mac:

```sh
spctl -a -vv /Applications/openDJ.app   # "accepted, source=Notarized Developer ID"
```

Notarization usually takes a few minutes. If it fails, the log shows a
submission id; `xcrun notarytool log <id> --apple-id … --team-id …` says why.

## What gets signed

- Hardened runtime and a secure timestamp, which notarization requires.
- Entitlements in `res/macos/opendj.entitlements`: only
  `com.apple.security.device.audio-input`, so microphone and line inputs keep
  working under the hardened runtime.

## In-app updates

openDJ checks GitHub's latest release when it starts (Settings → Help →
Check for updates). The macOS app installs an update itself only if the
download matches GitHub's checksum, passes Gatekeeper (notarized) and is
signed by the same Team ID as the running app, so every release must be
signed and notarized for updates to keep working. Builds older than the
updater (0.2.0 and before) need one manual download.

## openDJ Lite on the Mac App Store

The `macos-appstore` job in the release workflow builds openDJ Lite
(`--features lite`, bundle ID `app.opendj.lite`), signs it for the App Store
and uploads it to App Store Connect, where it shows up in TestFlight. It runs
on release tags only, and only once the secrets below are set. Nothing is
attached to the GitHub release. Store builds don't need notarizing.

One-time setup, as the team's Account Holder:

1. **Register the App ID.** At <https://developer.apple.com/account> →
   Certificates, Identifiers & Profiles → Identifiers → **+** → App IDs →
   App, with the explicit Bundle ID `app.opendj.lite`. Leave the
   capabilities as they are (App Sandbox is set by the app's entitlements).
2. **Create the two certificates.** In Xcode → Settings → Accounts →
   *Manage Certificates…* → **+**, add **Apple Distribution** and **Mac
   Installer Distribution**. In Keychain Access → *My Certificates*, select
   both ("Apple Distribution: …" and "3rd Party Mac Developer Installer:
   …"), right-click → *Export 2 items…*, save as `appstore.p12` with a
   password.
3. **Create the provisioning profile.** Profiles → **+** → Distribution →
   **Mac App Store Connect**, App ID `app.opendj.lite`, the Apple
   Distribution certificate. Download it (`openDJ_Lite.provisionprofile`).
4. **Create the app record.** At <https://appstoreconnect.apple.com> →
   Apps → **+** → New App: macOS, name **openDJ Lite**, bundle ID
   `app.opendj.lite`, SKU `opendj-lite`.
5. **Create an API key.** App Store Connect → Users and Access →
   Integrations → App Store Connect API → **+**, role **App Manager**.
   Download the `.p8` (only once) and note the Key ID and the Issuer ID.
6. **Add the secrets** (GitHub → Settings → Secrets and variables →
   Actions):

   | Secret | Value |
   | --- | --- |
   | `APPSTORE_CERTIFICATES` | `base64 -i appstore.p12 \| pbcopy` |
   | `APPSTORE_CERTIFICATES_PASSWORD` | the .p12 password |
   | `APPSTORE_PROFILE` | `base64 -i openDJ_Lite.provisionprofile \| pbcopy` |
   | `APPSTORE_API_KEY` | the whole text of the `.p8` file |
   | `APPSTORE_API_KEY_ID` | the Key ID |
   | `APPSTORE_API_ISSUER_ID` | the Issuer ID |

Then delete the exported files. The next release tag uploads a build; it
takes a few minutes to process before TestFlight offers it. To send a test
build between releases, run the Release workflow by hand (Actions → Release →
Run workflow) with **testflight** ticked.

To try the sandboxed app without the secrets, build with
`cargo build --release -p opendj --features lite` and run
`scripts/bundle-macos-appstore.sh target/release/opendj 0.0.0 1`: it makes
an ad-hoc signed `dist/openDJ Lite.app` with the sandbox on.

## Test builds and local builds

macOS remembers privacy permissions (Downloads, external drives, Apple Music,
other apps' data) by the app's code signature. A Developer ID signature names
the bundle id and team, the same in every build, so a permission given once
carries over to the next build and to releases. An ad-hoc signature is a hash
of one exact build, so each new ad-hoc build counts as a new app and asks for
every permission again.

- CI's `macos-app` test build (`opendj-macos` artifact) is signed with the
  same `MACOS_CERTIFICATE` secret, without notarization. Pull requests from
  forks don't get the secret and stay ad-hoc.
- `scripts/bundle-macos.sh` on a Mac with a *Developer ID Application* (else
  *Apple Development*) certificate in the keychain signs with it. Set
  `MACOS_SIGN_IDENTITY=-` for an ad-hoc signature.
