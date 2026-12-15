#!/bin/sh
# Builds dist/openDJ.app around a compiled binary and zips it as
# dist/opendj-macos.zip. Usage: scripts/bundle-macos.sh BINARY [VERSION [BUILD]]
# VERSION is what About openDJ and Finder show; it defaults to the version in
# Cargo.toml, the one the app itself reports, so the two always agree. BUILD
# goes in brackets after it in About (e.g. "test build abc1234"); it defaults
# to VERSION.
set -eu
binary=$1
version=${2:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
build=${3:-$version}

app=dist/openDJ.app/Contents
rm -rf dist/openDJ.app
mkdir -p "$app/MacOS" "$app/Resources"
cp "$binary" "$app/MacOS/opendj"
# The helper that runs audio plugins, built next to the app's binary.
helper="$(dirname "$binary")/opendj-plugin-host"
if [ -f "$helper" ]; then
  cp "$helper" "$app/MacOS/opendj-plugin-host"
else
  echo "warning: no $helper, so this build can't run audio plugins" >&2
fi
# openDJ Studio, which opens recordings (Open in Studio), built beside it.
studio="$(dirname "$binary")/opendj-studio"
if [ -f "$studio" ]; then
  cp "$studio" "$app/MacOS/opendj-studio"
else
  echo "warning: no $studio, so this build can't open recordings in Studio" >&2
fi
cp -R res/controllers "$app/Resources/controllers"
# The guided tour's demo tracks, once they are in the repository.
if [ -d res/demo ]; then cp -R res/demo "$app/Resources/demo"; fi

icons=dist/openDJ.iconset
mkdir -p "$icons"
for size in 16 32 128 256 512; do
  sips -z $size $size res/macos/opendj-1024.png --out "$icons/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) res/macos/opendj-1024.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Resources/openDJ.icns"

cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>openDJ</string>
  <key>CFBundleDisplayName</key><string>openDJ</string>
  <key>CFBundleIdentifier</key><string>app.opendj.openDJ</string>
  <key>CFBundleExecutable</key><string>opendj</string>
  <key>CFBundleIconFile</key><string>openDJ</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$build</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>openDJ plays your microphone and other inputs through the mixer.</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>app.opendj.openDJ.link</string>
      <key>CFBundleURLSchemes</key><array><string>opendj</string></array>
    </dict>
  </array>
  <key>NSLocalNetworkUsageDescription</key><string>Ableton Link shares tempo and beat with other music apps on your network.</string>
</dict>
</plist>
PLIST

# With MACOS_SIGN_IDENTITY set (e.g. "Developer ID Application"), signs for
# notarization: hardened runtime, secure timestamp and the entitlements.
# Without it, on a Mac that has a signing certificate in its keychain
# (Developer ID Application, else Apple Development), a local build is
# signed with that, without the timestamp. Otherwise, or with
# MACOS_SIGN_IDENTITY=-, an ad-hoc signature, and macOS asks before the
# first launch.
#
# Why a local build wants a real certificate: macOS remembers privacy
# permissions (Downloads, external drives, Apple Music…) by the app's
# signature. A certificate's signature names the app and team, the same in
# every build; an ad-hoc one is a hash of this exact build, so each new
# build counts as a new app and asks for them all again.
#
# The plugin helper is signed first, on its own: it alone may load plugins
# signed by other developers (disable-library-validation); the app keeps
# the full hardened runtime.
identity=${MACOS_SIGN_IDENTITY:-}
timestamp=--timestamp
if [ -z "$identity" ] && command -v security >/dev/null 2>&1; then
  found=$(security find-identity -v -p codesigning 2>/dev/null || true)
  for kind in "Developer ID Application" "Apple Development"; do
    if printf '%s\n' "$found" | grep -q "\"$kind: "; then
      identity=$kind
      timestamp=--timestamp=none
      echo "Signing with the keychain's \"$kind\" certificate (MACOS_SIGN_IDENTITY=- for ad-hoc)" >&2
      break
    fi
  done
fi
if [ "$identity" = "-" ]; then
  identity=
fi
if [ -n "$identity" ]; then
  if [ -f "$app/MacOS/opendj-plugin-host" ]; then
    codesign --force --options runtime "$timestamp" \
      --entitlements res/macos/plugin-host.entitlements \
      --sign "$identity" "$app/MacOS/opendj-plugin-host"
  fi
  if [ -f "$app/MacOS/opendj-studio" ]; then
    codesign --force --options runtime "$timestamp" \
      --entitlements res/macos/opendj.entitlements \
      --sign "$identity" "$app/MacOS/opendj-studio"
  fi
  codesign --force --options runtime "$timestamp" \
    --entitlements res/macos/opendj.entitlements \
    --sign "$identity" dist/openDJ.app
  codesign --verify --strict --verbose=2 dist/openDJ.app
else
  if [ -f "$app/MacOS/opendj-plugin-host" ]; then
    codesign --force --sign - "$app/MacOS/opendj-plugin-host"
  fi
  if [ -f "$app/MacOS/opendj-studio" ]; then
    codesign --force --sign - "$app/MacOS/opendj-studio"
  fi
  codesign --force --sign - dist/openDJ.app
fi
(cd dist && ditto -c -k --keepParent openDJ.app opendj-macos.zip)
