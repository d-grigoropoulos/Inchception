#!/bin/bash
# Select an existing valid local identity; never create or trust a certificate.
set -euo pipefail
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Run on macOS only." >&2
    exit 1
fi
if [[ $# -eq 0 ]]; then
    security find-identity -v -p codesigning
    echo "Create a Code Signing certificate in Keychain Access if necessary."
    echo "Then run: bash macos/setup-signing.sh FINGERPRINT"
    exit 0
fi
if [[ $# -ne 1 || ! "$1" =~ ^[0-9A-Fa-f]{40}$ ]]; then
    echo "Expected exactly one 40-character certificate fingerprint." >&2
    exit 2
fi
identity="$(printf '%s' "$1" | tr '[:lower:]' '[:upper:]')"
if ! security find-identity -v -p codesigning | awk -v id="$identity" '$2 == id { found=1 } END { exit !found }'; then
    echo "Identity is not listed as valid. Check certificate and private key in Keychain Access." >&2
    exit 1
fi
umask 077
config_dir="$HOME/Library/Application Support/Inchception"
mkdir -p "$config_dir"
tmp="$(mktemp "$config_dir/signing-identity.XXXXXX")"
trap 'rm -f "$tmp"' EXIT
printf '%s\n' "$identity" > "$tmp"
mv -f "$tmp" "$config_dir/signing-identity"
echo "Saved local signing identity. Run bash macos/build.sh --install."
