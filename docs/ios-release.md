# iOS TestFlight release

`.github/workflows/release-ios.yml` archives the iOS app on GitHub's arm64
macOS runner, signs it for App Store distribution, and uploads it to
TestFlight.

It needs two things a free Apple ID cannot provide:

- a **paid Apple Developer Program** membership (the source of `IOS_TEAM_ID`):
  App Store distribution signing and TestFlight are not available on the free
  tier, which only issues 7-day development profiles from Xcode on a Mac;
- an **App Store Connect app record** for `com.example.demokit` (App Store
  Connect → Apps → New App, iOS, bundle id `com.example.demokit`).

The watch app (`com.example.demokit.watchkitapp`) ships inside the phone app
bundle. It needs its own App ID and provisioning profile in the developer
portal, but no separate App Store Connect record: it appears in TestFlight with
the phone build.

## One-time setup

All of this happens once on a Mac (or in the Apple portals); the workflow
itself never talks to the developer portal for signing.

1. **App IDs.** Certificates, Identifiers & Profiles → Identifiers, add App IDs
   for `com.example.demokit` and `com.example.demokit.watchkitapp`. No
   capabilities are needed (App Groups was only for the old intents extension).
2. **Distribution certificate.** In Keychain Access → Certificate Assistant →
   Request a Certificate…, create a CSR, upload it in the developer portal to
   create an *Apple Distribution* certificate, then export that certificate
   **with its private key** from Keychain Access as `dist.p12`, setting a
   password.
3. **Provisioning profiles.** Developer portal → Profiles → Distribution → App
   Store, one for each App ID, selecting the distribution certificate. Download
   both `.mobileprovision` files.
4. **App Store Connect API key.** App Store Connect → Users and Access →
   Integrations → App Store Connect API → Team Keys, generate a key with
   **App Manager** (or Admin) access. Download `AuthKey_<KEYID>.p8`; the private
   key can only be downloaded once.

The workflow signs manually, and reads each profile's `Name`, `UUID` and
`application-identifier` out of the uploaded `.mobileprovision` files, so the
profile names in the secrets do not have to match anything. Distribution
profiles expire after a year: regenerate them before then and update the two
profile secrets.

## Secrets

Add these under Settings → Secrets and variables → Actions. "base64" means
base64 of the whole file; `base64 -i dist.p12 -o - | tr -d '\n' | pbcopy`
produces a single line, and plain `base64 -i file` also works (the workflow
strips line breaks).

| Secret | Value |
|---|---|
| `IOS_TEAM_ID` | 10-character Team ID (Membership Details) |
| `IOS_DIST_CERT_P12_BASE64` | base64 of `dist.p12` |
| `IOS_DIST_CERT_PASSWORD` | password set when exporting `dist.p12` |
| `IOS_PROFILE_APP_BASE64` | base64 of the App Store profile for `com.example.demokit` |
| `IOS_PROFILE_WATCH_BASE64` | base64 of the App Store profile for `com.example.demokit.watchkitapp` |
| `APPSTORE_API_KEY_ID` | the `<KEYID>` in `AuthKey_<KEYID>.p8` |
| `APPSTORE_API_ISSUER_ID` | Issuer ID shown above the team keys |
| `APPSTORE_API_KEY_P8_BASE64` | base64 of `AuthKey_<KEYID>.p8` |

Before it builds, the workflow checks that the `.p12` holds an Apple
Distribution identity and that each profile belongs to `IOS_TEAM_ID` and the
expected bundle id, so a swapped or expired secret fails immediately instead of
halfway through the archive.

## Running a release

- Push a tag: `git push origin v0.1.1` (any `v*` tag), or
- Actions → **iOS TestFlight Release** → Run workflow, optionally filling in a
  build number.

Every run sets `CFBundleVersion` to the workflow run number (or the
`build_number` input), because App Store Connect rejects a second upload of the
same build number for a version. Only the CI checkout's `Info.plist` copies are
rewritten for this; the marketing version stays what `Info.plist` says
(`CFBundleShortVersionString`, currently `0.1.0`). The archive step prints the
app and watch bundle versions it verified before uploading.

The workflow generates the `Groceries` project and scheme, the names the
xcodegen spec has after the App Intents fold-in. If the branch still generates
`Demo.xcodeproj`, change `XCODE_PROJECT`/`XCODE_SCHEME` at the top of the
workflow.

## Installing on iPhone and Apple Watch

1. In App Store Connect → TestFlight, wait for the build to finish processing
   and answer the export-compliance question if shown. Then add testers:
   - **Internal**: must be users on the App Store Connect team; no Beta App
     Review, available within minutes.
   - **External**: invited by email or a public link; the first external build
     goes through Beta App Review (usually about a day).
2. On the iPhone, install **TestFlight** from the App Store, accept the invite
   (or redeem the code), and install **groceries**.
3. The watch app arrives with it. Open the **Watch** app on the iPhone →
   groceries → Install, unless automatic app install is on. The watch needs
   watchOS 10 or later and a paired Apple Watch; it mirrors the phone's list
   over WatchConnectivity rather than syncing on its own.

## Free-account caveat

A free Apple ID cannot sign a build that uploads to TestFlight, so there is no
free-account path through this workflow. With a free account the only option is
a local Xcode run on a Mac with a cable, where the app installs directly and
the development profile expires after 7 days.
