#!/usr/bin/env bash
set -euo pipefail

REPO="huhichao/BoltDL"
APP_NAME="BoltDL.app"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This installer is for macOS only. On Windows, use scripts/install.ps1 or download from:"
  echo "https://github.com/${REPO}/releases/latest"
  exit 1
fi

ARCH="$(uname -m)"
case "$ARCH" in
  arm64) ASSET="BoltDL-macos-arm64.dmg" ;;
  x86_64) ASSET="BoltDL-macos-x64.dmg" ;;
  *)
    echo "Unsupported macOS architecture: $ARCH" >&2
    exit 1
    ;;
esac

DOWNLOAD_URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
TMP_DIR="$(mktemp -d)"
MOUNT_DIR="$TMP_DIR/mnt"
DMG_PATH="$TMP_DIR/$ASSET"

cleanup() {
  if mount | grep -q "$MOUNT_DIR"; then
    hdiutil detach "$MOUNT_DIR" -quiet || true
  fi
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

echo "Downloading ${ASSET}..."
curl -fL --progress-bar "$DOWNLOAD_URL" -o "$DMG_PATH"

mkdir -p "$MOUNT_DIR"
echo "Mounting disk image..."
hdiutil attach "$DMG_PATH" -mountpoint "$MOUNT_DIR" -nobrowse -quiet

if [[ -w "/Applications" ]]; then
  INSTALL_DIR="/Applications"
else
  INSTALL_DIR="$HOME/Applications"
  mkdir -p "$INSTALL_DIR"
fi

DEST_APP="${INSTALL_DIR}/${APP_NAME}"

# Close existing BoltDL instance if running
pkill -x boltdl 2>/dev/null || true
sleep 0.2

echo "Installing to ${DEST_APP}..."
rm -rf "$DEST_APP"
cp -R "${MOUNT_DIR}/${APP_NAME}" "$DEST_APP"

# Clear macOS quarantine attribute so unsigned open-source app opens smoothly
xattr -cr "$DEST_APP" 2>/dev/null || true
touch "$DEST_APP"

echo "BoltDL installed to ${DEST_APP}!"
open "$DEST_APP"
