# Chrome Web Store Listing — BoltDL — Fast Download Manager

> Last Updated: 2026-12-08

## Store Listing

**Extension Name** [REQUIRED]
BoltDL — Fast Download Manager

**Short Description** [REQUIRED]
Send browser downloads, authenticated links, magnets, and page media straight to the BoltDL desktop download manager.

**Detailed Description** [REQUIRED]
BoltDL — Fast Download Manager connects your browser directly to the native BoltDL desktop app so large files, authenticated links, torrents, and page media download at full bandwidth without manual copy-pasting.

Key features:
Automatic download handoff with your browser session intact so protected downloads and signed links work without 403 errors
Zero-loss offline fallback — if the BoltDL desktop app is closed, downloads continue in your browser normally
Smart filtering to skip small files, web pages, and form exports, plus per-site pause and Alt/Option-click temporary bypass
Right-click any link, image, audio, video, magnet link, or selected URLs to send them straight to BoltDL
Detect video and audio streams loaded on the current page and batch-grab downloadable page resources by category
Live speed indicator and quick pause, resume, and reveal-in-folder controls right from the toolbar popup
Bilingual English and Simplified Chinese interface with automatic light and dark appearance

How to use:
1. Install and open the BoltDL desktop app (macOS or Windows).
2. Install this extension — it connects automatically on your computer with zero manual port or token setup.
3. Click any download link as usual, right-click a link to send it to BoltDL, or open the toolbar popup to monitor speeds and grab page media.
4. Hold Alt (Option on macOS) while clicking a link whenever you want to use your browser's built-in downloader for that single file.

Privacy first:
Your download URLs, cookies, and page headers are sent exclusively to the BoltDL app running locally on your own computer. Nothing is ever transmitted to any remote server, and the extension includes zero analytics or tracking.

Support and source code:
https://github.com/huhichao/BoltDL

**Category** [REQUIRED]
Productivity

**Single Purpose** [REQUIRED]
Intercepts user-initiated browser downloads and sends links or page media to the local BoltDL desktop download manager.

**Primary Language** [REQUIRED]
English (with Simplified Chinese localization)

## Graphics & Assets

| Asset | Dimensions | Status | Filename |
|-------|-----------|--------|----------|
| Store Icon [REQUIRED] | 128×128 PNG | ✅ Ready | `extension/public/icons/icon-128.png` |
| Screenshot 1 [REQUIRED] | 1280×800 | ⬜ Not created | Popup connected state with live speeds & task controls |
| Screenshot 2 [RECOMMENDED] | 1280×800 | ⬜ Not created | Page resource grabber & media stream detection view |
| Screenshot 3 [RECOMMENDED] | 1280×800 | ⬜ Not created | Right-click context menu & options filter rules |
| Small Promo Tile [RECOMMENDED] | 440×280 | ⬜ Not created | BoltDL mark + "Native-Speed Browser Downloads" |
| Marquee Promo Tile | 1400×560 | ⬜ Not created | Optional store feature banner |

### Screenshot Notes
- Capture at 1280×800 on a clean browser window demonstrating: (1) toolbar popup showing connected status, live speed, and recent download progress; (2) page media & batch link grabber with category filters; (3) extension settings page showing domain/size rules and connection check.

## Permissions Justification

| Permission | Type | Justification |
|------------|------|---------------|
| `downloads` | permissions | Required to detect user-initiated file downloads, hand them off to the local BoltDL desktop app, and cancel the duplicate browser download only after BoltDL confirms the task was created. |
| `cookies` | permissions | Required to read session cookies for the specific URL being downloaded and pass them exclusively to the user's local BoltDL app on `127.0.0.1`, preventing 401/403 authentication errors on protected downloads. |
| `contextMenus` | permissions | Adds right-click menu options ("Download Link with BoltDL", "Download Media with BoltDL", "Download Selected Links with BoltDL") so users can manually send any link, media item, or magnet link. |
| `storage` | permissions | Persists user preferences (auto-intercept toggle, minimum file size, excluded domains/extensions, bridge port) and short-lived session state (active tab sniffed media list, temporary Alt-click bypass window). |
| `webRequest` | permissions | Used strictly in read-only, non-blocking mode to observe: (1) HTTP request methods and Referer/Authorization headers so POST-based exports are safely bypassed and hotlink-protected files succeed; (2) media response headers (`video/*`, `audio/*`, HLS/DASH playlists, and file size) so users can inspect and download streaming media on the active page. |
| `notifications` | permissions | Shows brief confirmation notifications when a download is handed off to BoltDL or alerts the user if BoltDL is not running during a manual right-click send. |
| `activeTab` | permissions | Grants temporary access to the active tab only when the user opens the popup or clicks "Grab Page Links" to scan downloadable links and toggle exclusion for the current site. |
| `scripting` | permissions | Runs a read-only link collector on the active tab strictly when the user clicks "Grab Page Links" inside the popup to list downloadable files on that page. |
| `http://*/*`, `https://*/*` | host_permissions | Needed so the extension can communicate with the local BoltDL desktop bridge on `http://127.0.0.1`, read cookies and headers for downloads from any website the user chooses to download from, detect media responses on the active page, and listen for the user's Alt/Option-click bypass shortcut. |

## Privacy & Data Use

### Data Collection

**Does the extension collect user data?** No

*(No user data is collected by the developer or transmitted off the user's device. Download URLs, cookies, and request headers are processed locally and forwarded exclusively to `127.0.0.1` on the user's own computer.)*

| Data Type | Collected? | Transmitted Off-Device? | Purpose | Shared with Third Parties? |
|-----------|-----------|------------------------|---------|---------------------------|
| Personally identifiable info | No | No | N/A | No |
| Health info | No | No | N/A | No |
| Financial info | No | No | N/A | No |
| Authentication info | Local only (not collected by developer) | No (sent only to `127.0.0.1`) | Preserve user login session when handing a download to local BoltDL | No |
| Personal communications | No | No | N/A | No |
| Location | No | No | N/A | No |
| Web history | No | No | N/A | No |
| User activity | No | No | N/A | No |
| Website content | Local only (on user action) | No (sent only to `127.0.0.1`) | Scan links on active tab when user clicks "Grab Page Links" | No |

### Data Use Certification
- [x] Data is NOT sold to third parties
- [x] Data is NOT used for purposes unrelated to the extension's core functionality
- [x] Data is NOT used for creditworthiness or lending purposes

## Privacy Policy

**Privacy Policy URL** [REQUIRED]
`https://github.com/huhichao/BoltDL/blob/main/extension/PRIVACY.md` *(create/publish before store submission — summary below)*

**Privacy Policy Summary:**
BoltDL — Fast Download Manager operates entirely on your local device. When you initiate a download or click a context menu / batch-grab action, the extension reads the target URL, page referrer, and relevant browser cookies strictly to forward that download task to the BoltDL desktop application listening on your own machine (`127.0.0.1`). The extension never transmits any data to external servers, never stores browsing history, and contains no analytics, telemetry, or third-party tracking scripts.

## Distribution

**Visibility**: Public
**Regions**: All regions

## Developer Info

**Publisher Name** [REQUIRED]
huhichao

**Contact Email** [REQUIRED]
*(Fill in developer contact email in Chrome Developer Dashboard)*

**Support URL / Email** [RECOMMENDED]
https://github.com/huhichao/BoltDL/issues

**Homepage URL** [RECOMMENDED]
https://github.com/huhichao/BoltDL

## Version History

| Version | Date | Changes | Status |
|---------|------|---------|--------|
| 0.2.0 | 2026-12-08 | Initial release: automatic download handoff with cookies/headers, zero-loss offline fallback, right-click menus, media stream sniffer, batch page link grabber, Alt/Option bypass, and bilingual popup/options UI. | Draft |

## Review Notes

### Known Issues / Limitations
- Requires the open-source BoltDL desktop app (`https://github.com/huhichao/BoltDL/releases`) to be running locally on port `16789` (auto-scans `16789–16793`). Without the desktop app running, the extension safely falls back to native browser downloads without interrupting the user.
- ZIP packaging via `npm run zip` (WXT) automatically excludes `node_modules/`, `.git/`, and `CHROMEWEBSTORE.md`.
