#!/usr/bin/env bash
set -euo pipefail

BUILD="${1:-8125}"
if [[ -z "$BUILD" ]]; then
  echo "Pass the PDFium build expected by pdfium-render (currently 8125)." >&2
  exit 2
fi

BASE="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${BUILD}"
DEST="vendor/pdfium"
mkdir -p "$DEST"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

curl -fL "$BASE/pdfium-mac-arm64.tgz" -o "$TMP/arm64.tgz"
curl -fL "$BASE/pdfium-mac-x64.tgz" -o "$TMP/x64.tgz"
mkdir -p "$TMP/arm64" "$TMP/x64"
tar -xzf "$TMP/arm64.tgz" -C "$TMP/arm64"
tar -xzf "$TMP/x64.tgz" -C "$TMP/x64"

ARM64="$(find "$TMP/arm64" -name libpdfium.dylib -print -quit)"
X64="$(find "$TMP/x64" -name libpdfium.dylib -print -quit)"
if [[ -z "$ARM64" || -z "$X64" ]]; then
  echo "Could not locate libpdfium.dylib in the downloaded archives." >&2
  exit 1
fi

mkdir -p "$DEST/mac-universal"
lipo -create "$ARM64" "$X64" -output "$DEST/mac-universal/libpdfium.dylib"
echo "PDFium $BUILD installed at $DEST/mac-universal/libpdfium.dylib"
