#!/bin/bash
# Build locally; optionally install the verified bundle in /Applications. No upload.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Run this script on macOS." >&2
    exit 1
fi
command -v cargo >/dev/null || { echo "Install Rust first (rustup.rs)." >&2; exit 1; }
xcrun --find swiftc >/dev/null || { echo "Install Xcode Command Line Tools: xcode-select --install" >&2; exit 1; }
# Store only the public certificate fingerprint, never keys or passwords.
# Explicit environment selection overrides the saved local choice.
config_dir="$HOME/Library/Application Support/Inchception"
identity_file="$config_dir/signing-identity"
identity="${FOCAL_SIGN_IDENTITY:-${INCHCEPTION_SIGN_IDENTITY:-}}"
if [[ -z "$identity" && -f "$identity_file" ]]; then
    identity="$(cat "$identity_file")"
fi
install=0
adhoc=0
for arg in "$@"; do
    case "$arg" in
        --install) install=1 ;;
        --adhoc) adhoc=1 ;;
        *) echo "Usage: bash macos/build.sh [--install | --adhoc]" >&2; exit 2 ;;
    esac
done
if [[ "$install" == 1 && ( "$adhoc" == 1 || "$identity" == "-" ) ]]; then
    echo "Installation requires a persistent signing identity." >&2
    exit 2
fi
if [[ "$adhoc" == 1 ]]; then identity="-"; fi
if pgrep -x Focal >/dev/null || pgrep -x Inchception >/dev/null; then
    echo "Quit Focal and any old Inchception copy normally before rebuilding." >&2
    exit 1
fi
if [[ -z "$identity" ]]; then
    echo "Select a persistent signing identity first:" >&2
    security find-identity -v -p codesigning >&2
    echo "Run bash macos/setup-signing.sh FINGERPRINT, then rebuild." >&2
    echo "For an explicitly temporary ad-hoc build: bash macos/build.sh --adhoc" >&2
    exit 1
fi
if [[ "$identity" != "-" ]]; then
    if [[ ! "$identity" =~ ^[0-9A-Fa-f]{40}$ ]]; then
        echo "Use the 40-character certificate fingerprint from security find-identity." >&2
        exit 1
    fi
    identity="$(printf '%s' "$identity" | tr '[:lower:]' '[:upper:]')"
    if ! security find-identity -v -p codesigning | awk -v id="$identity" '$2 == id { found=1 } END { exit !found }'; then
        echo "Configured identity is not a valid local signing identity. No ad-hoc fallback." >&2
        exit 1
    fi
else
    echo "Warning: ad-hoc signing may require Accessibility approval after rebuilding." >&2
fi
export MACOSX_DEPLOYMENT_TARGET=12.0
target_dir="$PWD/target"
cargo build --release --locked --bin focal-cli --target-dir "$target_dir"
bundle="$target_dir/macos/Focal.app"
legacy_bundle="$target_dir/macos/Inchception.app"
if [[ -d "$legacy_bundle" ]] && pgrep -f "$legacy_bundle/Contents/MacOS/Inchception" >/dev/null; then
    echo "Quit the old Inchception app before building Focal." >&2; exit 1
fi
stage="$(mktemp -d "$target_dir/focal-mac.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/Focal.app/Contents/MacOS" "$stage/Focal.app/Contents/Resources"
cp macos/Info.plist "$stage/Focal.app/Contents/Info.plist"
cp "$target_dir/release/focal-cli" "$stage/Focal.app/Contents/MacOS/focal-cli"
xcrun swiftc -swift-version 5 -O -framework AppKit -framework ApplicationServices -framework CoreGraphics \
    macos/Focal.swift -o "$stage/Focal.app/Contents/MacOS/Focal"
cp assets/focal.svg "$stage/Focal.app/Contents/Resources/focal.svg"
# Generate native .icns artwork using the local system Swift and iconutil.
mkdir -p "$stage/Focal.iconset"
xcrun swift macos/MakeIcon.swift "$stage/Focal.iconset"
iconutil -c icns "$stage/Focal.iconset" -o "$stage/Focal.app/Contents/Resources/Focal.icns"
codesign --force --sign "$identity" --timestamp=none "$stage/Focal.app/Contents/MacOS/focal-cli"
codesign --force --sign "$identity" --timestamp=none "$stage/Focal.app"
codesign --verify --deep --strict --verbose=2 "$stage/Focal.app"
echo "Designated requirement:"
codesign -d -r- "$stage/Focal.app"
comparison="$bundle"
if [[ ! -d "$comparison" && -d "$legacy_bundle" ]]; then comparison="$legacy_bundle"; fi
if [[ -d "$comparison" && "$identity" != "-" ]]; then
    old_requirement="$(codesign -d -r- "$comparison" 2>&1 | sed -n 's/^designated => //p')"
    new_requirement="$(codesign -d -r- "$stage/Focal.app" 2>&1 | sed -n 's/^designated => //p')"
    if [[ "$old_requirement" != "$new_requirement" ]]; then
        echo "Warning: signing requirement changed. Accessibility may need one-time reapproval." >&2
    fi
fi
mkdir -p "$target_dir/macos"
if [[ -d "$bundle" ]]; then
    # Refuse replacing an executing bundle. Retain the old app if build fails.
    if pgrep -f "$bundle/Contents/MacOS/Focal" >/dev/null; then
        echo "Quit Focal before updating." >&2; exit 1
    fi
    mv "$bundle" "$stage/previous.app"
fi
if ! mv "$stage/Focal.app" "$bundle"; then
    [[ ! -d "$stage/previous.app" ]] || mv "$stage/previous.app" "$bundle"
    exit 1
fi
echo "Built: $bundle"
if [[ "$install" == 1 ]]; then
    FOCAL_SIGN_IDENTITY="$identity" bash macos/install.sh
else
    echo "Install persistently signed build with: bash macos/install.sh"
    echo "Temporary development launch: open \"$bundle\""
fi
