# BoltDL Browser Extension

Official Manifest V3 browser extension for **BoltDL** (Chrome, Edge, Brave, Arc, and Firefox).

## Features

- **Zero-config local connection**: Automatically discovers the local BoltDL desktop bridge (`127.0.0.1:16789..16793`) with Origin + custom header CSRF protection — no manual token copy-pasting required.
- **Authenticated download interception**: Automatically passes `Cookie` (including `HttpOnly` and incognito stores), `Referer`, `User-Agent`, `Authorization`, and resolved filename to BoltDL.
- **Zero-loss offline fallback**: Only cancels the browser download *after* BoltDL confirms task creation. When BoltDL is closed, browser downloads proceed normally.
- **Smart filtering**: Skips `blob:`/`data:` URLs, `POST`-initiated downloads, tiny files (configurable, default `1 MB`), excluded extensions, and excluded domains; always supports `.torrent` auto-P2P interception.
- **Right-click & batch grabber**: Right-click links, media, or selected text (`http(s)://`, `magnet:?`, `thunder://`, `qqdl://`, `flashget://`), or click **Grab Page Links** in the popup to batch-filter and send page resources.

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
