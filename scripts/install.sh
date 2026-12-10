#!/usr/bin/env bash
set -euo pipefail

REPO="huhichao/BoltDL"
GITEE_REPO="chaocloud/BoltDL"
APP_NAME="BoltDL.app"
MIRROR="${BOLTDL_MIRROR:-github}"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This installer is for macOS only. On Windows, use scripts/install.ps1 or download from:"
  echo "  GitHub: https://github.com/${REPO}/releases/latest"
  echo "  Gitee:  https://gitee.com/${GITEE_REPO}/releases"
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
if [[ "$MIRROR" == "gitee" ]]; then
  echo "Resolving latest release from Gitee mirror (${GITEE_REPO})..."
  GITEE_JSON="$(curl -fsSL --connect-timeout 10 "https://gitee.com/api/v5/repos/${GITEE_REPO}/releases/latest" 2>/dev/null || true)"
  GITEE_URL="$(printf '%s' "$GITEE_JSON" | grep -oE "https://gitee\.com/${GITEE_REPO}/releases/download/[^\"]*/${ASSET}" | head -n 1 || true)"
  if [[ -n "$GITEE_URL" ]]; then
    DOWNLOAD_URL="$GITEE_URL"
  else
    echo "Gitee release asset not found yet; falling back to GitHub..."
  fi
fi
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
