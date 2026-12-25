#!/bin/bash
# Used by both the native installer window and the Terminal installer.
# This script only installs the signed helper from its own app bundle.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
umask 077

fail() { printf 'Tideframe: %s\n' "$*" >&2; exit 1; }

[[ $# == 0 ]] || fail 'The bundled installer takes no arguments.'
[[ $EUID != 0 ]] || fail 'Run as your own user, without sudo.'
[[ ${HOME-} == /* && $HOME != / && -d $HOME && -O $HOME ]] ||
    fail 'A home directory owned by your user is required.'

contents=$(cd -P "$(dirname "$0")/.." && pwd)
source_cli="$contents/Helpers/tideframe"
bin="$HOME/.local/bin"
target="$bin/tideframe"
requirement='anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "6W25BKKZA5" and identifier "com.siatrak.tideframe"'

verify_cli() {
    [[ -f $1 && ! -L $1 ]] && codesign --verify --strict -R="$requirement" "$1"
}

verify_cli "$source_cli" || fail 'The bundled renderer failed its signature check.'
# Check each parent before creating anything beneath it.
for dir in "$HOME" "$HOME/.local" "$bin"; do
    [[ ! -L $dir ]] || fail "Refusing to install through a symbolic link at $dir."
    if [[ ! -e $dir ]]; then mkdir "$dir"; fi
    [[ -d $dir && -O $dir && -w $dir ]] || fail "Your user must own and be able to write to $dir."
    mode=$(stat -f '%Lp' "$dir")
    (( (8#$mode & 022) == 0 )) || fail "Other users can write to $dir. Check its permissions."
done
if [[ -e $target || -L $target ]]; then
    verify_cli "$target" || fail "Move the existing file or link at $target first. It is not a signed Tideframe release."
fi

# Stage on the same volume so a failed verification cannot destroy an old install.
stage=$(mktemp -d "$bin/.tideframe.XXXXXXXX")
trap 'rm -f "$stage/tideframe"; rmdir "$stage"' EXIT
trap 'exit 1' HUP INT TERM
cp "$source_cli" "$stage/tideframe"
chmod 755 "$stage/tideframe"
verify_cli "$stage/tideframe" || fail 'The copied renderer failed its signature check.'
version=$("$stage/tideframe" --version) || fail 'The renderer could not run on this Mac.'
[[ $version == "tideframe 0.3.0" ]] || fail "Unexpected renderer version ($version)."
if [[ -x $target ]] && cmp -s "$target" "$stage/tideframe"; then
    printf '%s is already installed at %s\n' "$version" "$target"
else
    mv -hf "$stage/tideframe" "$target"
    printf 'Installed %s at %s\n' "$version" "$target"
fi
