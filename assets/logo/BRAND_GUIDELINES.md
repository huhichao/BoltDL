# BoltDL Brand & Logo Usage Guide

## 1. Logo System

| Variant | File | Primary Use |
| :--- | :--- | :--- |
| **Primary Symbol (Colour)** | `assets/logo/boltdl-symbol-color.svg` | Product UI, marketing, dark & light headers |
| **Small-Size Optical Cut** | `assets/logo/boltdl-symbol-small.svg` | 16–24 px favicons, macOS Menu Bar |
| **Windows Tray** | `assets/logo/boltdl-windows-tray.svg` · `dist/desktop/boltdl-tray.ico` | Transparent small-size lightning bolt |
| **Horizontal Lockup (Light / Dark)** | `assets/logo/boltdl-horizontal-color.svg` / `boltdl-horizontal-dark.svg` | README banner, website nav, release graphics |
| **Stacked Lockup** | `assets/logo/boltdl-stacked-color.svg` | Square hero cards, splash headers, stickers |
| **Standalone Wordmark** | `assets/logo/boltdl-wordmark-black.svg` | Co-branding & tight horizontal spaces |
| **App Icon** | `assets/logo/boltdl-app-icon.svg` · `assets/logo/boltdl-windows.svg` · `dist/desktop/BoltDL.icns` · `dist/desktop/boltdl.ico` | macOS Dock / Finder & Windows Taskbar / Explorer |
| **Monochrome / Reversed** | `assets/logo/dist/symbol/boltdl-symbol-{black,white,mono-0f6fff}.svg` | Menu bar template icon, single-ink print, dark overlays |

## 2. Colour Palette

| Role | Name | HEX | RGB | Usage |
| :--- | :--- | :--- | :--- | :--- |
| **Primary** | Bolt Electric Blue | `#0F6FFF` | `15, 111, 255` | Main bolt-arrow body, primary CTA buttons, active download accent |
| **Highlight** | Mach Cyan | `#22C7FF` | `34, 199, 255` | Upper floating impulse wedge, active segment spark |
| **Dark Neutral** | Obsidian | `#111318` | `17, 19, 24` | Wordmark on light backgrounds |
| **App Tile** | Deep Space | `#233C60` → `#0A142B` | `15, 19, 27` | App icon rounded-square container |
| **Dark-Mode Boost** | Electric Blue (Dark) | `#2A85FF` / `#38D4FF` | `42, 133, 255` / `56, 212, 255` | Symbol on dark backgrounds (`boltdl-horizontal-dark.svg`) |

## 3. Clear Space & Minimum Sizes

- **Clear space**: Maintain at least **`0.5×`** of the upper impulse bar height (`20` units on the 256 grid) empty around all sides of the symbol and lockups.
- **Minimum size**:
  - Symbol (standard): `24 px` (use `boltdl-symbol-small.svg` or `boltdl-menubar-black-16.png` below `24 px`, down to `16 px`).
  - Horizontal lockup: `110 px` wide minimum.
- **Typography**: The `BoltDL` wordmark is custom-constructed as pure geometric SVG paths (zero live `<text>` font dependencies). For accompanying UI / documentation copy, pair with native system sans (`SF Pro` / `PingFang SC` on macOS; `Segoe UI Variable` / `Microsoft YaHei UI` on Windows) with tabular digits (`tabular-nums`) for live speeds.

## 4. Misuse (Do Not)

- Do not rotate, stretch, skew, or flip the Velocity Bolt (its 60° slant and downward tip are fixed).
- Do not add drop shadows, outer glows, bevels, or rainbow gradients.
- Do not place the `#0F6FFF` symbol directly on low-contrast blue or mid-grey backgrounds; switch to `boltdl-symbol-white.svg` or `boltdl-horizontal-dark.svg`.
- Do not close or shrink the air gap between the upper Mach Cyan impulse streak and the lower Electric Blue bolt-arrow.
