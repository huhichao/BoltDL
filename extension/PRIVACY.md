# Privacy Policy — BoltDL Browser Extension

**Last Updated:** 2026-12-08

## Summary

**BoltDL — Fast Download Manager** does not collect, sell, or transmit your personal data to any remote server. Everything happens locally on your own computer.

## What Data the Extension Accesses Locally

To hand off downloads from your browser to the BoltDL desktop application running on your device, the extension locally reads:

- **Download URLs and filenames** for downloads you start or right-click.
- **Session cookies, Referer, User-Agent, and Authorization headers** strictly for the URL being downloaded, so protected downloads work without 401/403 errors.
- **Active tab links and media response headers** strictly when you browse pages with streaming media or click **Grab Page Links** in the popup.
- **Extension settings** (minimum file size, excluded domains/extensions, bridge port), saved locally in your browser's storage.

## Where Data Goes

- All download payloads are sent **exclusively** to `http://127.0.0.1` (your own computer) where the local BoltDL desktop app listens.
- The extension makes **zero** network requests to any developer-controlled or third-party server.
- No analytics, telemetry, ads, or crash trackers are included.

## Contact

If you have questions about this privacy policy, please open an issue at:
https://github.com/huhichao/BoltDL/issues
