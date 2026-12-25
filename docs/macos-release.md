# Releasing the Apple Silicon installer

The Finder window and [Terminal installer](../install.sh) use the same signed disk image. Both call the [bundled installation script](../packaging/macos/install-cli.sh) and place a single executable in the user's home directory. The renderer embeds the starter, JSON Schema and the JavaScript bridge for [trusted Remotion projects](remotion.md). The demo and JSON renderer work on their own. Project input uses the user's Node installation and project dependencies. The disk image does not include Node, Remotion, a browser or FFmpeg.

## Build a local test image

Use an Apple Silicon Mac, Xcode with command line tools, stable Rust with its documentation component, Python 3.9+, FFmpeg with ffprobe and a [supported Node version](../benchmarks/remotion/package.json) with npm. Use a clean checkout of the exact commit you will tag. For a new version, update the Cargo package and lockfile, installer plist, version check in `packaging/macos/install-cli.sh` and release version in `install.sh`. On the default branch leave the installer pinned to the published version until the new release is live. Use the candidate version on the release commit and run `scripts/test-installer --release` there. Increment the app's build number. Keep the team and three signing identifiers consistent.

```sh
(cd benchmarks/remotion && npm ci --no-audit --no-fund && node node_modules/.bin/remotion browser ensure)
./scripts/check
./scripts/cargo build --locked --release
./scripts/cargo test --locked -- --ignored
./scripts/smoke
./scripts/smoke-remotion --browser
./scripts/package-macos test
./scripts/test-installer
```

The local image is ad hoc signed for development. Keep it local. The production installer must reject it. The test serves files from a temporary folder with the normal checksum and signature checks intact. It covers unsupported systems, failures and a bad signature.

## Sign and notarize

Use a **Developer ID Application** signing identity with a private key in the login keychain. The script selects the matching team. If several certificates match, set `TIDEFRAME_IDENTITY` to the intended certificate's SHA-1 fingerprint. Configure a local notary credential profile or use the Apple Notary API through an authenticated App Store Connect client. Keep credentials out of this checkout.

```sh
version=$(plutil -extract CFBundleShortVersionString raw packaging/macos/Info.plist)
out="build/macos/$version"
image="$out/Tideframe-macos-arm64.dmg"
./scripts/package-macos sign
xcrun notarytool submit "$image" --keychain-profile "$NOTARY_PROFILE" --wait
```

The script signs the nested renderer first, then the installer app with the hardened runtime, then the compressed disk image. Each receives a secure timestamp. Submit only the outer image. Record the submission ID. If a wait times out, check that submission before trying another upload. Read Apple's log for any rejected submission.

After Apple reports **Accepted**, attach the ticket to the same disk image, validate the staple and Gatekeeper assessment, and produce checksums.

```sh
./scripts/package-macos finish
./scripts/test-installer --release
cli="$out/volume/Install Tideframe.app/Contents/Helpers/tideframe"
./scripts/smoke --binary "$cli"
./scripts/smoke-remotion --browser --binary "$cli"
```

The release test exercises the real disk image in temporary home directories. It renders the example TitleCard TSX entry with the installed CLI in native mode. It also verifies reinstallation, the standalone demo, literal titles, preservation of existing files and rejection of writable or redirected directories. Also test both buttons on the Finder installer on a separate test account. Test an actual quarantined download before advertising compatibility with a new OS. Building for version 13 alone does not test every supported system.

## Publish

Tag the verified commit with `v` followed by its version. Attach only `Tideframe-macos-arm64.dmg` and `SHA256SUMS` from the versioned release folder to that GitHub release. Do not modify a published image. Give replacements a new version. Check the public download, checksum and installer from a fresh user directory. Update the default branch only when its referenced release exists.

Publish the reviewed copy of `install.sh` at [the website installer](https://tideframe.strq.dev/install.sh). Compare the served bytes with the tagged script. Use a clean home directory to check the on-page install and demo commands. Keep the web installer pinned to a working release during the update.

The download is versioned. The checksum detects corruption. Apple code-signing requirements separately pin the team, certificate type and identifier for each executable and disk image. The downloaded installer itself is executable code. Review it before running it. To pin the script too, download it from the tagged release source, for example [v0.2.0](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/v0.2.0/install.sh).

[Apple distribution guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution) · [Notarization workflow](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow) · [Developer ID certificates](https://developer.apple.com/help/account/certificates/create-developer-id-certificates/)
