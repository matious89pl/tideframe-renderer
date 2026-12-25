#!/bin/bash
# Download a specific release and verify it before running any code from it.
# Compatible with the Bash 3.2 that ships with macOS. No sudo or shell edits.
set -euo pipefail
original_path=$PATH
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
umask 077

version=0.3.0
asset=Tideframe-macos-arm64.dmg
base="https://github.com/matious89pl/tideframe-renderer/releases/download/v$version"
signer='anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "6W25BKKZA5"'
work=
mount=

fail() { printf 'Tideframe: %s\n' "$*" >&2; exit 1; }
usage() {
    printf '%s\n' 'Usage: install.sh [--demo [TITLE]]' \
        'Install Tideframe in ~/.local/bin on Apple Silicon with macOS 13 or later.' \
        'Use --demo to also render a clip under ~/Movies/Tideframe and print JSON.'
}
cleanup() {
    if [[ -n $mount && -d $mount ]]; then
        # A failed attach can leave an empty directory on the host disk.
        if ! rmdir "$mount" 2>/dev/null && ! diskutil eject "$mount" >/dev/null 2>&1; then
            printf 'Eject %s when finished.\n' "$mount" >&2
        fi
    fi
    if [[ -n $work ]]; then
        rm -f "$work/$asset" "$work/SHA256SUMS"
        rmdir "$work" 2>/dev/null || true
    fi
}
download() {
    curl -qfsSL --proto '=https' --proto-redir '=https' --retry 2 \
        --connect-timeout 15 --max-time 180 -o "$work/$1" "$base/$1" ||
        fail "Could not download $base/$1. Check your connection and the release page."
}

main() {
    case ${1-} in
        -h|--help) usage; return ;;
        --demo) [[ $# -le 2 ]] || fail 'Pass the title as one quoted argument.' ;;
        '') [[ $# == 0 ]] || fail 'Use --help for usage.' ;;
        *) fail 'Use --help for usage.' ;;
    esac
    [[ $EUID != 0 ]] || fail 'Run as your own user, without sudo.'
    [[ $(uname -s) == Darwin && $(sysctl -in hw.optional.arm64) == 1 ]] ||
        fail 'Tideframe needs an Apple Silicon Mac.'
    local os
    os=$(sw_vers -productVersion)
    [[ ${os%%.*} -ge 13 ]] || fail 'Tideframe needs macOS 13 or later.'
    [[ ${HOME-} == /* && $HOME != / && -d $HOME && -O $HOME ]] ||
        fail 'A home directory owned by your user is required.'

    work=$(mktemp -d /private/tmp/tideframe.XXXXXXXX)
    trap cleanup EXIT
    trap 'exit 1' HUP INT TERM
    local image="$work/$asset" sum expected app
    printf 'Downloading Tideframe %s for Apple Silicon…\n' "$version" >&2
    download SHA256SUMS
    download "$asset"
    # The release contains a single image. Never pass a remote filename to a shell.
    [[ $(stat -f %z "$work/SHA256SUMS") -le 256 ]] || fail 'Unexpected checksum file.'
    expected=$(cat "$work/SHA256SUMS")
    sum=$(openssl dgst -sha256 -r "$image")
    [[ $expected == "${sum%% *}  $asset" ]] || fail 'The disk image checksum did not match.'

    printf 'Checking the Apple Developer ID and Gatekeeper assessment…\n' >&2
    codesign --verify --strict -R="$signer and identifier \"com.siatrak.tideframe.dmg\"" "$image" ||
        fail 'The disk image signature did not match Tideframe.'
    spctl --assess --type open --context context:primary-signature "$image" ||
        fail 'Gatekeeper could not verify this release.'

    mount="$work/volume"
    if [[ ${os%%.*} -ge 27 ]]; then
        diskutil image attach --readOnly --nobrowse --mountPoint "$mount" "$image" >/dev/null
    else
        hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$mount" "$image"
    fi
    app="$mount/Install Tideframe.app"
    codesign --verify --strict --deep -R="$signer and identifier \"com.siatrak.tideframe.installer\"" "$app" ||
        fail 'The installer signature did not match Tideframe.'
    [[ $(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist") == "$version" ]] ||
        fail 'Unexpected installer version.'
    /bin/bash "$app/Contents/Resources/install-cli.sh" >&2
    cleanup
    trap - EXIT HUP INT TERM

    if [[ :$original_path: != *":$HOME/.local/bin:"* ]]; then
        printf '%s\n' "For this shell, run" "  export PATH=\"\$HOME/.local/bin:\$PATH\"" >&2
    fi
    if [[ ${1-} == --demo ]]; then
        "$HOME/.local/bin/tideframe" demo -- "${2-Hello Motion}"
    else
        printf '%s\n' "To make a clip, run" "  \"\$HOME/.local/bin/tideframe\" demo" >&2
    fi
}

main "$@"
