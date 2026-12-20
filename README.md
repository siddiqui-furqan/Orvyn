<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/Orvyn-Brand-Assets/SVG/orvyn-logo-dark-outlined.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/branding/Orvyn-Brand-Assets/SVG/orvyn-logo-light-outlined.svg">
    <img alt="Orvyn" src="assets/branding/Orvyn-Brand-Assets/PNG/orvyn-logo-dark.png" width="320">
  </picture>
</p>

<h3 align="center">A lightweight, native Windows radial launcher and local file toolkit built with Rust.</h3>

<p align="center">
  <a href="https://github.com/siddiqui-furqan/Orvyn/releases/tag/v2.0.0"><strong>Orvyn v2.0.0</strong></a> ·
  <a href="https://github.com/siddiqui-furqan/Orvyn/releases/download/v2.0.0/Orvyn-Setup-V2.exe">Download Installer</a> ·
  <a href="https://github.com/siddiqui-furqan/Orvyn/releases/download/v2.0.0/Orvyn-V2-Portable.zip">Download Portable</a> ·
  <a href="https://github.com/siddiqui-furqan/Orvyn/releases/download/v2.0.0/SHA256SUMS.txt">SHA-256</a> ·
  <a href="LICENSE">MIT License</a>
</p>

---

**Orvyn** brings your everyday apps, shortcuts, workspaces, and local file operations into a fast radial menu triggered by a single mouse gesture or hotkey. It runs as a single native Windows executable powered by **Rust, Win32, `tiny-skia`, and `fontdue`**—with no Electron, WebView, Node.js, or background services.

## Screenshots

| Home Dashboard | Wheel Editor |
| :---: | :---: |
| ![Orvyn V2 Home Dashboard](docs/screenshots/dashboard.png) | ![Orvyn V2 Wheel Editor](docs/screenshots/settings-slices.png) |
| Live wheel preview, workspace pills, and quick actions dock | Clean Basic & Action tabs, icon modes, and slice management |

| Workspaces | Appearance & Themes |
| :---: | :---: |
| ![Orvyn V2 Workspaces](docs/screenshots/settings-workspaces.png) | ![Orvyn V2 Appearance](docs/screenshots/settings-appearance.png) |
| Separate wheels per context with custom accents and hotkeys | Obsidian (dark), Alabaster (light), wheel tint, and geometry controls |

| File Tools Overview | File Tools Preferences |
| :---: | :---: |
| ![Orvyn V2 File Tools Overview](docs/screenshots/file-tools-overview.png) | ![Orvyn V2 File Tools Preferences](docs/screenshots/file-tools-preferences.png) |
| Unified drag-and-drop conversion and editing inside Orvyn | Output folder, compression quality, and notification controls |

<details>
<summary>More screenshots: Animations, Color Picker, Input & FFmpeg Setup</summary>

| Entrance Animations | Native HSV Color Picker |
| :---: | :---: |
| ![Orvyn V2 Entrance Animations](docs/screenshots/appearance-animations.png) | ![Orvyn V2 Color Picker](docs/screenshots/color-picker.png) |

| Input & Custom Trigger | FFmpeg Engine Setup |
| :---: | :---: |
| ![Orvyn V2 Input and Shortcuts](docs/screenshots/input-shortcuts.png) | ![Orvyn V2 FFmpeg Engine](docs/screenshots/file-tools-ffmpeg.png) |

</details>

## What Orvyn Does

Instead of juggling separate docks, shortcut tools, and file converters, Orvyn keeps everything in one lightweight tray application:

1. **Summon a radial menu around your cursor** with a quick mouse hold or flick.
2. **Switch workspaces** for different contexts (*General*, *Gaming*, *Work*, *Streaming*, or your own).
3. **Drag files straight onto the wheel** in File Explorer to convert, edit, archive, or batch-process them locally.

## Core Features

- **Native Rust & Win32 architecture:** Single static executable (~5.4 MB) with ~87 MB working set while idle and zero browser runtime overhead.
- **Mouse- & keyboard-triggered wheel:** Low-level `WH_MOUSE_LL` trigger (default: **Middle Mouse Button**) plus `Shift + Right Hold`, optional side buttons via **Custom Trigger**, and global hotkeys.
- **Direction & Pointer selection:** Flick past the center hub in Direction mode, or hover directly over tiles in Pointer mode.
- **Nested radial folders:** Organize actions into multi-level submenus with a center Back hub and keyboard navigation (`1–9`, `Backspace`, `Esc`).
- **Multiple workspaces:** Dedicated wheel layouts, icons, accent colors, and optional hotkeys per context.
- **Cohesive icons & theming:** Bundled monochrome vector icons, native `.exe`/`.lnk` Shell icon extraction, website favicons, custom PNG/ICO overrides, **Obsidian** (dark) & **Alabaster** (light) themes, and a native **HSV Color Picker**.
- **Entrance animations:** Seven distinct motion styles (`Bloom`, `Sweep`, `Cascade`, `Pop`, `Orbit`, `Fade`, `None`) with reduced-motion support and live `Replay Preview`.
- **Wheel Editor & Start Menu discovery:** Visual Basic/Action editor, drag-and-drop reordering, shortcut recorder, Start Menu app browser, and global search (`Ctrl+F`).

## File Tools

Built directly inside Orvyn (`Overview`, `Batch`, `Activity`, `Engines`, `Preferences`):

- **Images:** Convert between `PNG`, `JPG`, `WebP`, `BMP`, `TIFF`, `ICO`, and `PDF`; resize, crop, rotate (`90°`/`180°`/`270°`), flip, watermark, and strip EXIF metadata.
- **PDFs:** Image-to-PDF conversion, merge, split, and rotate pages.
- **Archives:** Create, inspect, and extract `ZIP` (built-in) and `7-Zip` formats (via bundled `7z.exe` separate child process).
- **Subtitles & structured data:** `SRT`/`VTT` and `CSV`/`JSON` conversions.
- **Drag-to-wheel workflows:** `Shift + Drag` opens the **Convert** wheel and `Ctrl + Shift + Drag` opens the **Edit** wheel—both inheriting your active workspace accent color.
- **Activity & diagnostics:** Live progress, cancel/retry, collision-safe filenames, persistent job history, auto-dismissing status banners, wrapped multi-line error cards, `Copy Details`, and `Open Windows Security` guidance for protected folders.

## Installation

### Windows Installer (Recommended)

1. Download [`Orvyn-Setup-V2.exe`](https://github.com/siddiqui-furqan/Orvyn/releases/download/v2.0.0/Orvyn-Setup-V2.exe) from the [v2.0.0 release](https://github.com/siddiqui-furqan/Orvyn/releases/tag/v2.0.0).
2. Run the installer (per-user install under `%LOCALAPPDATA%\Programs\Orvyn`—no administrator privileges required).
3. Launch Orvyn from the Start Menu or optional desktop shortcut.
4. Your configuration and data in `%APPDATA%\Orvyn\` are preserved across upgrades and uninstalls.

### Portable Edition

1. Download [`Orvyn-V2-Portable.zip`](https://github.com/siddiqui-furqan/Orvyn/releases/download/v2.0.0/Orvyn-V2-Portable.zip).
2. Extract to any writable folder.
3. Run `orvyn.exe`. All settings and job history stay isolated inside `<exe_dir>/data/`.

Verify downloads anytime against [`SHA256SUMS.txt`](https://github.com/siddiqui-furqan/Orvyn/releases/download/v2.0.0/SHA256SUMS.txt).

## Basic Usage & Gestures

| Action | Default Gesture |
| :--- | :--- |
| Open radial launcher wheel | Hold **Middle Mouse Button** (or flick) |
| Alternative trigger | **Shift + Right Hold** (configurable in *Input & Shortcuts*) |
| Optional side buttons | Record via *Input & Shortcuts → Custom Trigger…* |
| Convert dragged files | **Shift + Drag** from File Explorer |
| Edit dragged files | **Ctrl + Shift + Drag** from File Explorer |
| Navigate open wheel | Mouse aim / `1–9` / `Backspace` (parent) / `Esc` (close) |
| Global search in app | `Ctrl + F` |

Quick clicks on your trigger button pass through unchanged to normal applications.

## System Requirements

- **OS:** Windows 10 or Windows 11 (x64)
- **Runtime dependencies:** None (static native binary)
- **Optional:** [FFmpeg](https://ffmpeg.org/) for audio/video conversion and trimming

## Optional Engines & Dependencies

- **Built-in (offline, MIT):** Image processing, PDF operations, ZIP archives, subtitles, structured data, and file hashing work immediately with zero extra setup.
- **7-Zip (separate LGPL binary):** Bundled alongside the portable and installer editions as `7z.exe` / `7z.dll` (never statically linked) for extended archive support.
- **FFmpeg (optional, not bundled):** Enables audio/video conversion, trimming, and media operations. Install it directly from **File Tools → Engines → Install FFmpeg** (uses official `winget` package `Gyan.FFmpeg` and verifies `ffmpeg -version`), or download it from [ffmpeg.org](https://ffmpeg.org/download.html).

See [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) for full dependency and license details.

## Privacy & Local Processing

Orvyn processes all files, shortcuts, and settings **locally on your computer**:

- No telemetry, analytics, accounts, or cloud uploads.
- File conversions run strictly on-device.
- Network requests occur only when fetching a website favicon for a URL slice you explicitly configure (or when you click *Install FFmpeg* via `winget`).

## Building from Source

Requirements: **Rust** (`x86_64-pc-windows-gnu` target), **MinGW-w64** (`x86_64-w64-mingw32-gcc` and `windres` in `PATH`), and optionally **Inno Setup 6** for the installer.

```powershell
cargo test -- --test-threads=1
cargo build --release
```

To package the portable edition and installer:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build_release_v2.ps1
```

## Troubleshooting

### Windows Controlled Folder Access blocks saving files

If Windows Defender Controlled Folder Access protects folders such as `Pictures`, `Documents`, or `Desktop`, Orvyn cannot write converted outputs there until permitted. Orvyn will report *"Windows protected this folder from modification."* with two safe options:

1. **Choose a different output folder** (for example, `Downloads`) in **File Tools → Preferences**.
2. **Allow Orvyn in Windows Security:** open *Virus & threat protection → Ransomware protection → Allow an app through Controlled folder access*, then add your `orvyn.exe` executable if you trust it.

### Mouse trigger does not fire inside elevated apps

Windows prevents non-elevated processes from receiving hooks over administrator windows unless Orvyn is run at matching privileges.

### Trigger conflicts with an app

Switch to **Shift + Right Hold** or record a **Custom Trigger** in *Input & Shortcuts*, or configure fullscreen suppression (`Pause Fullscreen` / `Pause Games`).

## Contributing & License

Contributions are welcome! Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) before opening a pull request. Security reports can follow [`SECURITY.md`](SECURITY.md).

Licensed under the [MIT License](LICENSE).
