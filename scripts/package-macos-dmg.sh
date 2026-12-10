#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="BoltDL"
BUNDLE_ID="com.boltdl.desktop"
BIN_PATH="$ROOT_DIR/target/release/boltdl"
VERSION="0.3.0"
OUT_DMG="$ROOT_DIR/target/release/BoltDL.dmg"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin) BIN_PATH="$2"; shift 2 ;;
    --version) VERSION="${2#v}"; shift 2 ;;
    --out) OUT_DMG="$2"; shift 2 ;;
    *)
      echo "Usage: $0 [--bin PATH] [--version VER] [--out DMG_PATH]" >&2
      exit 1
      ;;
  esac
done

if [[ ! -x "$BIN_PATH" ]]; then
  echo "Error: executable not found at $BIN_PATH" >&2
  exit 1
fi

TMP_DIR="$(mktemp -d)"
STAGE_DIR="$TMP_DIR/stage"
RW_DMG="$TMP_DIR/rw.dmg"
MOUNT_DIR=""

cleanup() {
  if [[ -n "$MOUNT_DIR" && -d "$MOUNT_DIR" ]]; then
    hdiutil detach "$MOUNT_DIR" -force >/dev/null 2>&1 || true
  fi
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

mkdir -p "$STAGE_DIR"
APP_BUNDLE="$STAGE_DIR/${APP_NAME}.app"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$BIN_PATH" "$APP_BUNDLE/Contents/MacOS/boltdl"
chmod +x "$APP_BUNDLE/Contents/MacOS/boltdl"

ICON_SRC="$ROOT_DIR/assets/logo/dist/desktop/BoltDL.icns"
ICON_PLIST=""
if [[ -f "$ICON_SRC" ]]; then
  cp "$ICON_SRC" "$APP_BUNDLE/Contents/Resources/BoltDL.icns"
  ICON_PLIST="    <key>CFBundleIconFile</key>
    <string>BoltDL</string>"
fi

cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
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

codesign --force --deep --sign - "$APP_BUNDLE" >/dev/null

# Add Applications symlink for drag-to-install UX
ln -s /Applications "$STAGE_DIR/Applications"

# Include custom drag-to-Applications Retina background artwork
BG_SRC="$ROOT_DIR/assets/dmg/dmg-background.png"
HAS_BG=0
if [[ -f "$BG_SRC" ]]; then
  mkdir -p "$STAGE_DIR/.background"
  cp "$BG_SRC" "$STAGE_DIR/.background/dmg-background.png"
  HAS_BG=1
fi

# Build writable DMG first so Finder can persist window bounds, icon positions, and background
hdiutil create \
  -volname "$APP_NAME" \
  -srcfolder "$STAGE_DIR" \
  -fs HFS+ \
  -fsargs "-c c=64,a=16,e=16" \
  -format UDRW \
  "$RW_DMG" >/dev/null

ATTACH_OUT="$(hdiutil attach -readwrite -noverify -noautoopen "$RW_DMG" 2>/dev/null || true)"
MOUNT_DIR="$(echo "$ATTACH_OUT" | awk -F'\t' '/\/Volumes\// {print $NF; exit}')"

if [[ -n "$MOUNT_DIR" && -d "$MOUNT_DIR" ]]; then
  # Set volume icon if available
  if [[ -f "$ICON_SRC" ]]; then
    cp "$ICON_SRC" "$MOUNT_DIR/.VolumeIcon.icns" || true
    if command -v SetFile >/dev/null 2>&1; then
      SetFile -a C "$MOUNT_DIR" >/dev/null 2>&1 || true
    fi
  fi

  # Apply Finder visual layout (icon size, positions, background). Tolerate headless CI without Finder GUI.
  if [[ "$HAS_BG" -eq 1 ]]; then
    VOL_NAME="$(basename "$MOUNT_DIR")"
    osascript <<APPLESCRIPT >/dev/null 2>&1 || true
tell application "Finder"
    tell disk "${VOL_NAME}"
        open
        set current view of container window to icon view
        set toolbar visible of container window to false
        set statusbar visible of container window to false
        set the bounds of container window to {200, 120, 800, 528}
        set viewOptions to the icon view options of container window
        set arrangement of viewOptions to not arranged
        set icon size of viewOptions to 104
        set text size of viewOptions to 13
        set background picture of viewOptions to file ".background:dmg-background.png"
        set position of item "${APP_NAME}.app" of container window to {168, 196}
        set position of item "Applications" of container window to {432, 196}
        close
        open
        update without registering applications
        delay 1
        close
    end tell
end tell
APPLESCRIPT
  fi

  sync
  sleep 1
  for _ in 1 2 3 4 5; do
    if hdiutil detach "$MOUNT_DIR" >/dev/null 2>&1; then
      MOUNT_DIR=""
      break
    fi
    sleep 1
  done
  if [[ -n "$MOUNT_DIR" ]]; then
    hdiutil detach "$MOUNT_DIR" -force >/dev/null 2>&1 || true
    MOUNT_DIR=""
  fi
fi

mkdir -p "$(dirname "$OUT_DMG")"
rm -f "$OUT_DMG"
hdiutil convert \
  "$RW_DMG" \
  -format UDZO \
  -imagekey zlib-level=9 \
  -o "$OUT_DMG" >/dev/null

echo "Created DMG: $OUT_DMG"
