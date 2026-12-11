#!/bin/bash
# Install an existing persistently signed build. Never re-sign or upload it.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == Darwin && $# == 0 ]] || { echo "Run bash macos/install.sh on macOS." >&2; exit 2; }
source_bundle="$PWD/target/macos/Focal.app"
destination="/Applications/Focal.app"
identity_file="$HOME/Library/Application Support/Inchception/signing-identity"
identity=""
if [[ -f "$identity_file" ]]; then identity="$(cat "$identity_file")"; fi
# Use the same explicit override order as build.sh.
if [[ -n "${INCHCEPTION_SIGN_IDENTITY:-}" ]]; then identity="$INCHCEPTION_SIGN_IDENTITY"; fi
if [[ -n "${FOCAL_SIGN_IDENTITY:-}" ]]; then identity="$FOCAL_SIGN_IDENTITY"; fi
if [[ ! "$identity" =~ ^[0-9A-Fa-f]{40}$ ]]; then
    echo "Select a persistent signing identity before installing." >&2; exit 1
fi
identity="$(printf '%s' "$identity" | tr '[:lower:]' '[:upper:]')"
if ! security find-identity -v -p codesigning | awk -v id="$identity" '$2 == id { found=1 } END { exit !found }'; then
    echo "Configured signing identity is not valid." >&2; exit 1
fi
bundle_id() { /usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist"; }
verify() {
    [[ "$(bundle_id "$1")" == com.inchception.local ]] &&
    codesign --verify --deep --strict --verbose=2 "$1" &&
    codesign --verify -R="identifier \"com.inchception.local\" and certificate leaf = H\"$identity\"" "$1"
}
quit_check() {
    if pgrep -x Focal >/dev/null || pgrep -x Inchception >/dev/null; then
        echo "Quit Focal and any old Inchception copy normally before installing." >&2
        return 1
    fi
}
quit_check
[[ -d "$source_bundle" && ! -L "$source_bundle" ]] || { echo "Build Focal first." >&2; exit 1; }
verify "$source_bundle" || { echo "The source bundle is not signed with the configured identity." >&2; exit 1; }
[[ -w /Applications ]] || { echo "/Applications is not writable. Copy the verified bundle via Finder with authorization." >&2; exit 1; }
if [[ -e "$destination" || -L "$destination" ]]; then
    [[ -d "$destination" && ! -L "$destination" && "$(bundle_id "$destination")" == com.inchception.local ]] ||
        { echo "Refusing to replace an unexpected existing /Applications/Focal.app." >&2; exit 1; }
fi
lock="/Applications/.focal-install.lock"
mkdir "$lock" || { echo "Another install may be active; inspect $lock before retrying." >&2; exit 1; }
stage=""
cleanup() {
    rc=$?
    trap - EXIT
    if [[ -n "$stage" ]]; then
        if [[ -d "$stage/previous.app" ]]; then
            echo "Previous app retained at $stage/previous.app. Inspect before deleting." >&2
        else
            rm -rf "$stage"
        fi
    fi
    rmdir "$lock" || true
    exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
stage="$(mktemp -d /Applications/.focal-install.XXXXXX)"
ditto "$source_bundle" "$stage/Focal.app"
verify "$stage/Focal.app"
quit_check
if [[ -e "$destination" || -L "$destination" ]]; then
    [[ -d "$destination" && ! -L "$destination" && "$(bundle_id "$destination")" == com.inchception.local ]] ||
        { echo "Destination changed; refusing replacement." >&2; exit 1; }
    old_requirement="$(codesign -d -r- "$destination" 2>&1 | sed -n 's/^designated => //p' || true)"
    new_requirement="$(codesign -d -r- "$stage/Focal.app" 2>&1 | sed -n 's/^designated => //p')"
    if [[ "$old_requirement" != "$new_requirement" ]]; then
        echo "Warning: signing requirement changed; Accessibility may require reapproval." >&2
    fi
    mv "$destination" "$stage/previous.app"
fi
if ! mv "$stage/Focal.app" "$destination"; then
    if [[ -d "$stage/previous.app" && ! -e "$destination" && ! -L "$destination" ]]; then mv "$stage/previous.app" "$destination" || true; fi
    echo "Installation failed; previous app restored if possible." >&2
    exit 1
fi
if ! verify "$destination"; then
    if mv "$destination" "$stage/failed.app"; then
        if [[ -d "$stage/previous.app" ]]; then mv "$stage/previous.app" "$destination" || true; fi
    fi
    echo "Installed signature verification failed; previous app restored if possible." >&2
    exit 1
fi
if [[ -d "$stage/previous.app" ]]; then rm -rf "$stage/previous.app"; fi
echo "Installed: $destination"
codesign -d -r- "$destination"
echo "Open with: open /Applications/Focal.app"
