#!/bin/bash
# Build the macOS prototype on this Mac only; no remote build or install.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Run this script on macOS." >&2
    exit 1
fi
command -v cargo >/dev/null || { echo "Install Rust first (rustup.rs)." >&2; exit 1; }
xcrun --find swiftc >/dev/null || { echo "Install Xcode Command Line Tools: xcode-select --install" >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=12.0
target_dir="$PWD/target"
cargo build --release --locked --bin inchception-cli --target-dir "$target_dir"
bundle="$target_dir/macos/Inchception.app"
stage="$(mktemp -d "$target_dir/inchception-mac.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/Inchception.app/Contents/MacOS" "$stage/Inchception.app/Contents/Resources"
cp macos/Info.plist "$stage/Inchception.app/Contents/Info.plist"
cp "$target_dir/release/inchception-cli" "$stage/Inchception.app/Contents/MacOS/inchception-cli"
xcrun swiftc -swift-version 5 -O -framework AppKit -framework ApplicationServices -framework CoreGraphics \
    macos/Inchception.swift -o "$stage/Inchception.app/Contents/MacOS/Inchception"
cp assets/inchception.svg "$stage/Inchception.app/Contents/Resources/inchception.svg"
# Generate native .icns artwork using the local system Swift and iconutil.
mkdir -p "$stage/Inchception.iconset"
xcrun swift macos/MakeIcon.swift "$stage/Inchception.iconset"
iconutil -c icns "$stage/Inchception.iconset" -o "$stage/Inchception.app/Contents/Resources/Inchception.icns"
codesign --force --sign - "$stage/Inchception.app/Contents/MacOS/inchception-cli"
codesign --force --sign - "$stage/Inchception.app"
mkdir -p "$target_dir/macos"
if [[ -d "$bundle" ]]; then
    # Refuse replacing an executing bundle. Retain the old app if build fails.
    if pgrep -f "$bundle/Contents/MacOS/Inchception" >/dev/null; then
        echo "Quit Inchception before updating." >&2; exit 1
    fi
    mv "$bundle" "$stage/previous.app"
fi
if ! mv "$stage/Inchception.app" "$bundle"; then
    [[ ! -d "$stage/previous.app" ]] || mv "$stage/previous.app" "$bundle"
    exit 1
fi
echo "Built: $bundle"
echo "Open with: open \"$bundle\""
