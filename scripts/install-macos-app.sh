#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="BoltDL"
BUNDLE_ID="com.boltdl.desktop"
VERSION="${VERSION:-0.2.0}"
INSTALL_DIR="${INSTALL_DIR:-/Applications}"
SKIP_BUILD=0

for arg in "$@"; do
  case "$arg" in
    --no-build) SKIP_BUILD=1 ;;
    *)
      echo "Usage: $0 [--no-build]" >&2
      exit 1
      ;;
  esac
done

cd "$ROOT_DIR"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  if [[ -f "$ROOT_DIR/extension/package.json" ]] && command -v npm >/dev/null 2>&1; then
    echo "Building browser extension bundle (embedded offline into BoltDL)..."
    (
      cd "$ROOT_DIR/extension"
      if [[ ! -d node_modules ]]; then
        npm ci
      fi
      npm run build
    )
  fi
  echo "Building release binary..."
  cargo build --release -p boltdl-desktop
fi

BIN_PATH="$ROOT_DIR/target/release/boltdl"
if [[ ! -x "$BIN_PATH" ]]; then
  echo "Error: release binary not found at $BIN_PATH" >&2
  exit 1
fi

STAGE_APP="$ROOT_DIR/target/release/${APP_NAME}.app"
DEST_APP="${INSTALL_DIR}/${APP_NAME}.app"
ICON_SRC="$ROOT_DIR/assets/logo/dist/desktop/BoltDL.icns"

rm -rf "$STAGE_APP"
mkdir -p "$STAGE_APP/Contents/MacOS" "$STAGE_APP/Contents/Resources"

cp "$BIN_PATH" "$STAGE_APP/Contents/MacOS/boltdl"
chmod +x "$STAGE_APP/Contents/MacOS/boltdl"

ICON_PLIST=""
if [[ -f "$ICON_SRC" ]]; then
  cp "$ICON_SRC" "$STAGE_APP/Contents/Resources/BoltDL.icns"
  ICON_PLIST="    <key>CFBundleIconFile</key>
    <string>BoltDL</string>"
fi

cat > "$STAGE_APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>zh_CN</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleExecutable</key>
    <string>boltdl</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
${ICON_PLIST}
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.utilities</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key>
            <string>BoltDL Protocol</string>
            <key>CFBundleURLSchemes</key>
            <array>
                <string>boltdl</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$STAGE_APP" >/dev/null

# Stop any running instance before replacing the installed bundle
pkill -x boltdl 2>/dev/null || true
sleep 0.2

rm -rf "$DEST_APP"
cp -R "$STAGE_APP" "$DEST_APP"
touch "$DEST_APP"

echo "Installed: $DEST_APP"
