#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

cargo="${CARGO:-cargo}"
target_dir="$root/target"
output="$root/apple/SansonCore/Generated"
staging="$(mktemp -d "${TMPDIR:-/tmp}/sanson-swift.XXXXXXXX")"
trap 'rm -rf "$staging"' EXIT

"$cargo" build --locked -p sanson-ffi --features bindgen --target-dir "$target_dir"
# Xcode handles stripping the linked app; Rust needn't strip the intermediate archives.
CARGO_PROFILE_RELEASE_STRIP=none "$cargo" build --locked -p sanson-ffi --lib --release --target-dir "$target_dir" \
    --target aarch64-apple-darwin --target x86_64-apple-darwin

mkdir -p "$staging/generated/Swift" "$staging/headers" "$staging/bindings"
"$target_dir/debug/sanson-bindgen" generate \
    --metadata-no-deps "$target_dir/debug/libsanson_ffi.dylib" \
    --language swift --out-dir "$staging/bindings"
cp "$staging/bindings/sanson_ffi.swift" "$staging/generated/Swift/"
cp "$staging/bindings/sanson_ffiFFI.h" "$staging/headers/"
cp "$staging/bindings/sanson_ffiFFI.modulemap" "$staging/headers/module.modulemap"

lipo -create \
    "$target_dir/aarch64-apple-darwin/release/libsanson_ffi.a" \
    "$target_dir/x86_64-apple-darwin/release/libsanson_ffi.a" \
    -output "$staging/libsanson_ffi.a"
xcodebuild -create-xcframework -library "$staging/libsanson_ffi.a" \
    -headers "$staging/headers" -output "$staging/generated/sanson_ffiFFI.xcframework"

mkdir -p "$output"
rm -rf "$output/sanson_ffiFFI.xcframework"
mv "$staging/generated/sanson_ffiFFI.xcframework" "$output/"
mkdir -p "$output/Swift"
mv "$staging/generated/Swift/sanson_ffi.swift" "$output/Swift/"
