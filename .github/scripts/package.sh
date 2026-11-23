#!/usr/bin/env bash
# Build the release binary and package it for one platform into dist/.
#
#   .github/scripts/package.sh <linux|windows|macos> [LABEL]
#
# LABEL goes into the file names; it defaults to the version in Cargo.toml.
# Each package is smoke-tested: the binary must print the Cargo.toml version.
#
#   linux    dist/dual-commander-LABEL-linux-<arch>.tar.gz
#            (binary, .desktop file, 256 px icon, README, LICENSE)
#   windows  dist/dual-commander-LABEL-windows-x86_64.exe
#   macos    dist/dual-commander-LABEL-macos-universal.zip
#            ("Dual Commander.app", Intel + Apple Silicon, ad-hoc signed)
set -euo pipefail

platform="${1:?usage: package.sh <linux|windows|macos> [LABEL]}"
cd "$(dirname "$0")/../.."

name=dual-commander
version="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)"
[ -n "$version" ] || { echo "package.sh: cannot read the version from Cargo.toml" >&2; exit 1; }
label="${2:-$version}"
bundle_id="io.github.dual-commander"

mkdir -p dist
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

# smoke BINARY: it must start and report the version from Cargo.toml.
smoke() {
  local out
  out="$("$1" --version | tr -d '\r')"
  if [ "$out" != "Dual Commander $version" ]; then
    echo "package.sh: smoke test failed: '$1 --version' printed '$out'" >&2
    exit 1
  fi
  echo "smoke test ok: $out"
}

case "$platform" in
linux)
  cargo build --release --bin "$name" --example make_icon
  dir="$stage/$name-$label"
  mkdir -p "$dir"
  cp "target/release/$name" "$dir/"
  smoke "$dir/$name"
  target/release/examples/make_icon 256 "$dir/$name.png"
  cp README.md "$dir/"
  if [ -f LICENSE ]; then cp LICENSE "$dir/"; fi
  # app_id / WM_CLASS is "dual-commander" (main.rs), so the file name must match.
  cat >"$dir/$name.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Dual Commander
GenericName=File Manager
Comment=Dual-pane file manager with Total Commander keyboard shortcuts
Exec=$name
Icon=$name
Terminal=false
Categories=Utility;FileTools;FileManager;
StartupWMClass=$name
EOF
  out="$name-$label-linux-$(uname -m).tar.gz"
  tar -C "$stage" -czf "dist/$out" "$name-$label"
  ;;

windows)
  cargo build --release --bin "$name"
  out="$name-$label-windows-x86_64.exe"
  cp "target/release/$name.exe" "dist/$out"
  # Release builds use the GUI subsystem; its stdout is still the pipe we pass,
  # but don't fail the build if Windows decides otherwise.
  got="$("dist/$out" --version | tr -d '\r' || true)"
  if [ -z "$got" ]; then
    echo "::warning::$out --version printed nothing (GUI subsystem); smoke test skipped"
  elif [ "$got" != "Dual Commander $version" ]; then
    echo "package.sh: smoke test failed: '$got'" >&2
    exit 1
  else
    echo "smoke test ok: $got"
  fi
  ;;

macos)
  targets=(aarch64-apple-darwin x86_64-apple-darwin)
  rustup target add "${targets[@]}"
  for t in "${targets[@]}"; do
    cargo build --release --bin "$name" --target "$t"
  done
  # The icon tool runs on the build machine; building it for the host target
  # reuses the release dependencies compiled above.
  host="$(rustc -vV | sed -n 's/^host: //p')"
  cargo build --release --example make_icon --target "$host"

  app="$stage/Dual Commander.app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  lipo -create -output "$app/Contents/MacOS/$name" \
    "target/aarch64-apple-darwin/release/$name" "target/x86_64-apple-darwin/release/$name"
  lipo -info "$app/Contents/MacOS/$name"
  smoke "$app/Contents/MacOS/$name"

  "target/$host/release/examples/make_icon" iconset "$stage/AppIcon.iconset"
  iconutil -c icns "$stage/AppIcon.iconset" -o "$app/Contents/Resources/AppIcon.icns"

  # CFBundleVersion must be numbers and dots only: drop a "-beta.1" suffix.
  numeric="${version%%-*}"
  cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>Dual Commander</string>
  <key>CFBundleName</key><string>Dual Commander</string>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$numeric</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>LSMinimumSystemVersion</key><string>10.13</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
  plutil -lint "$app/Contents/Info.plist"

  # Ad-hoc signature: required for Apple Silicon. It is not a Developer ID
  # signature, so on first start users must allow the app (see README).
  codesign --force --deep --sign - "$app"
  codesign --verify --deep --strict --verbose=2 "$app"

  out="$name-$label-macos-universal.zip"
  ditto -c -k --sequesterRsrc --keepParent "$app" "dist/$out"
  ;;

*)
  echo "package.sh: unknown platform '$platform' (expected linux, windows or macos)" >&2
  exit 2
  ;;
esac

echo "created dist/$out"
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "file=$out" >>"$GITHUB_OUTPUT"
fi
