# BoltDL Browser Extension

Official Manifest V3 browser extension for **BoltDL** (Chrome, Edge, Brave, Arc, and Firefox).

## Features

- **Zero-config local connection**: Automatically discovers the local BoltDL desktop bridge (`127.0.0.1:16789..16793`) with Origin + custom header CSRF protection — no manual token copy-pasting required.
- **Authenticated download interception**: Automatically passes `Cookie` (including `HttpOnly` and incognito stores), `Referer`, `User-Agent`, `Authorization`, and resolved filename to BoltDL.
- **Zero-loss offline fallback**: Only cancels the browser download *after* BoltDL confirms task creation. When BoltDL is closed, browser downloads proceed normally.
- **Smart filtering & Alt bypass**: Skips `blob:`/`data:` URLs, `POST`-initiated downloads, tiny files (configurable, default `1 MB`), excluded extensions, and excluded domains; always supports `.torrent` auto-P2P interception; hold `Alt` (`Option` on macOS) while clicking any link to bypass interception once.
- **Media stream sniffer & batch grabber**: Passively captures active-tab video/audio/HLS stream responses (`.mp4`, `.webm`, `.m3u8`, `.mpd`, audio, with file size) and combines them with DOM link scanning in **Grab Page Links**.
- **One-click desktop launch**: When BoltDL is offline, click **Launch BoltDL App** in the popup to wake the desktop app via the `boltdl://open` protocol.

## Build & Load Locally

```bash
cd extension
npm install

# Chrome / Edge / Brave / Arc (Manifest V3)
npm run build
# Load unpacked from: extension/.output/chrome-mv3

# Firefox
npm run build:firefox
# Load temporary add-on from: extension/.output/firefox-mv2/manifest.json

# Package release ZIPs
npm run zip
npm run zip:firefox
```

## Development & Tests

```bash
cd extension
npm run typecheck
npm test
npm run dev
```
