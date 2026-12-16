<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/Orvyn-Brand-Assets/SVG/orvyn-logo-dark-outlined.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/branding/Orvyn-Brand-Assets/SVG/orvyn-logo-light-outlined.svg">
    <img alt="Orvyn" src="assets/branding/Orvyn-Brand-Assets/PNG/orvyn-logo-dark.png" width="320">
  </picture>
</p>

<h3 align="center">Orvyn — A lightweight radial launcher for Windows.</h3>
<p align="center"><em>Your desktop. Your actions. One gesture.</em></p>

<p align="center">
  <a href="https://github.com/siddiqui-furqan/Orvyn/releases/latest">Download Latest Release</a> ·
  <a href="#installation">Installation</a> ·
  <a href="#usage-guide">Usage Guide</a> ·
  <a href="#development">Build from Source</a> ·
  <a href="LICENSE">MIT License</a>
</p>

---

**Orvyn** brings your everyday shortcuts, applications, files, websites, and workspaces into a fast radial menu triggered by a mouse gesture or hotkey. It runs as a single native Windows process written in Rust and Win32, resting quietly in the system tray until you call it.

## Screenshots

| Radial Wheel | Nested Folder |
| :---: | :---: |
| ![Orvyn Radial Wheel](docs/screenshots/radial-wheel.png) | ![Orvyn Nested Radial Folder](docs/screenshots/nested-radial-wheel.png) |
| Floating circular icon tiles, radial scrim, and outside label pill | Multi-level folders with a center Back hub and extracted native icons |

| Main Dashboard | Wheel & Slice Editor |
| :---: | :---: |
| ![Orvyn Dashboard](docs/screenshots/dashboard.png) | ![Orvyn Slice Editor](docs/screenshots/settings-slices.png) |
| Status diagnostics, workspace switcher, and live wheel preview | Drag-and-drop reordering, nested folders, shortcut recorder, and icon picker |

| Workspaces | Appearance (Dark & Light) |
| :---: | :---: |
| ![Orvyn Workspaces](docs/screenshots/settings-workspaces.png) | ![Orvyn Appearance](docs/screenshots/settings-appearance.png) |
| Separate wheel sets per context with per-workspace colors and hotkeys | Live-previewed dark/light themes, accent colors, opacity, and geometry |

<details>
<summary>More screenshots: First-Launch Welcome & Frosted Light Theme</summary>

| Welcome Tour | Frosted Light Theme |
| :---: | :---: |
| ![Orvyn Welcome](docs/screenshots/welcome.png) | ![Orvyn Light Theme](docs/screenshots/settings-appearance-light.png) |

</details>

## Why Orvyn Exists

Windows desktop customization can easily become unnecessarily complicated. Users often end up installing separate utilities for docks, launchers, shortcuts, widgets, and visual tweaks—each adding background overhead, separate settings panels, and fragmented workflows. Changing how your desktop behaves starts feeling like managing half a dozen independent apps.

I created Orvyn to explore a simpler, cohesive, and lightweight way to keep everyday actions within reach. Instead of embedding a browser engine or splitting functionality across background services, the goal is to make desktop interactions faster and cleaner inside one native Windows binary without getting in your way.

## Features

- **Native Rust & Win32 Architecture:** Single static native executable powered by Win32, `tiny-skia`, and `fontdue`—no Electron, WebView, Node.js, or helper daemons.
- **Mouse-Triggered Radial Wheel:** Opens smoothly around your cursor via a low-level `WH_MOUSE_LL` trigger (default: **Middle Mouse Button**, with optional Custom Trigger support for `XButton1` / `XButton2`) on hold or flick, while passing quick clicks through unchanged.
- **Direction & Pointer Selection:** Aim anywhere past the center hub in Direction mode, or hover directly over tiles in Pointer mode.
- **Nested Radial Folders:** Organize tiles into multi-level radial folders (up to 4 levels deep) with an intuitive center Back hub, keyboard support, and breadcrumb context pill.
- **Customizable Center Hub Action:** Configure the center hub to Cancel, do None, launch an app, run a shortcut, open a file/URL, or open the Workspace Picker.
- **Multiple Workspaces:** Maintain separate radial wheels (pre-seeded with *General*, *Gaming*, *Work*, and *Streaming*), each with custom colors, icons, sizes, and optional hotkeys.
- **Global Hotkeys:** Optional keyboard shortcuts to open the wheel cleanly or jump straight to specific workspaces.
- **Cohesive Icon System:**
  - Embedded library of monochrome vector icons (`copy`, `paste`, `cut`, `undo`, `redo`, `screenshot`, `terminal`, `folder`, `browser`, `globe`, `music`, `media`, `settings`, `workspace`, `home`, `back`, and more).
  - Asynchronous native `.exe` / `.lnk` Shell icon extraction cached on disk.
  - Website favicon fetching over WinHTTP (when PNG/ICO favicons are served cleanly) with vector fallback.
  - Selectable per-slice `Auto`, `Native`, `Vector`, or `Custom` file icon modes.
- **Searchable Start Menu Discovery:** Asynchronous Start Menu app browser inside Settings to add installed Windows apps in one click.
- **Built-in Dashboard & 8-Section Settings:** Searchable sidebar (`Ctrl+F`), visual slice/folder editor, drag-and-drop slice ordering, shortcut key recorder, inline validation, theme/opacity/blur/size sliders, reduced-motion support, and a shared live wheel preview.
- **Portable & Installer Editions:** Isolated `data/` portable storage or per-user Windows installation with `%APPDATA%\RadialWheel\` legacy migration.
- **Reliable Tray & Single-Instance Lifecycle:** Guided first-launch setup, silent background tray startup afterward, single-instance window forwarding, fullscreen suppression policy, and clean shutdown.

## Installation

Download the latest release files from the [GitHub Releases page](https://github.com/siddiqui-furqan/Orvyn/releases):

### Option A: Portable Edition ([Orvyn-Portable-V1.zip](https://github.com/siddiqui-furqan/Orvyn/releases/download/v1.0.0/Orvyn-Portable-V1.zip))

Recommended if you want zero installation steps or want to keep Orvyn on a sync/USB drive.

1. Download `Orvyn-Portable-V1.zip` from Releases.
2. Extract the archive to a writable folder of your choice.
3. Run `orvyn.exe`.
4. Complete the short Guided Tour (choose a starting workspace and optional startup preference).
5. Hold your configured trigger button (default: **Middle Mouse Button**) for 180 ms (or flick 26 px) to open the wheel.

### Option B: Windows Installer ([Orvyn-Setup-V1.exe](https://github.com/siddiqui-furqan/Orvyn/releases/download/v1.0.0/Orvyn-Setup-V1.exe))

Recommended for standard per-user Windows integration. Requires **no administrator privileges** by default.

1. Download `Orvyn-Setup-V1.exe` from Releases.
2. Run the setup wizard (choose optional Desktop shortcut or Launch-with-Windows task if desired).
3. Launch **Orvyn** or **Orvyn Settings** from the Start Menu.
4. Upgrading runs cleanly without overwriting your configuration; uninstalling removes program files and shortcuts while preserving your configuration folder.

### Configuration Storage Locations

Orvyn keeps Portable and Installed data strictly separated so the two editions never overwrite each other:

| Mode | Activation Condition | Settings & Icon Cache Location |
| :--- | :--- | :--- |
| **Portable** | `portable.flag`, `data/` folder, `--portable`, or `ORVYN_PORTABLE=1` beside `orvyn.exe` | `<portable-folder>\data\config.toml` and `icon_cache\` *(falls back to AppData with a warning only if the folder is read-only)* |
| **Installed** | Default when not in Portable mode | `%APPDATA%\Orvyn\config.toml` and `icon_cache\` |

> Existing configurations found in `%APPDATA%\RadialWheel\config.toml` are automatically migrated to `%APPDATA%\Orvyn\config.toml` on first launch in Installed mode while leaving the original file untouched.

## Usage Guide

1. **Open the Wheel:** Press and hold **Middle Mouse Button** for ~180 ms—or flick the pointer while holding—anywhere on screen. Quick clicks pass through normally.
2. **Select an Action:** Move toward the action tile you want and release the mouse button.
3. **Use Nested Folders:** Aim at any folder tile (marked with a small badge) and release; the folder stays open interactively. Click any child tile, press `Right`/`Left`/`Home`/`Enter`, click the center hub, or press `Backspace`/`Esc` to return or close.
4. **Switch Workspaces:** Scroll the mouse wheel while the menu is open, press number keys `1–9`, select a Workspace Picker tile, or configure a global hotkey in **Settings → Workspaces**.
5. **Customize Tiles & Icons:** Open **Settings** from the Dashboard or tray menu (`Orvyn Settings`), open **Wheel & Slices**, pick an Action Type (`Keys`, `App`, `File`, `URL`, `Folder`, `Space`, `Picker`), and click **Icon Picker** to choose from built-in vector icons or a custom `.png`/`.ico`/`.exe`.
6. **Configure Startup:** Toggle *Start with Windows* and *Show dashboard on every launch* in the Dashboard or **System & Startup**.
7. **Exit Orvyn:** Closing the Dashboard or Settings keeps Orvyn active in the system tray. Right-click the Orvyn tray icon and choose **Quit** (or click **Quit Orvyn** in the Dashboard) to exit completely.

## Performance

Orvyn is built directly against native Windows APIs in Rust rather than Electron, Tauri, or WebView2, keeping static size small (~2 MB `orvyn.exe` compiled with LTO and symbol stripping) and avoiding persistent idle polling when no wheel or settings window is open.

- **Measured on local verification run** *(Windows 10/11 x86_64 desktop, 2560×1440 display at 150% DPI scaling, Portable build `Orvyn-Portable-v0.1.0`, measured via `TotalProcessorTime` over 2-second idle intervals and `WorkingSet64`)*:
  - **Idle CPU while in tray:** `0.00%` (typical; one transition run measured `0.78%` immediately post-wheel close before timers settled)
  - **Working set memory:** ~`31 MB` idle in tray after onboarding; ~`57–60 MB` after loading Start Menu discovery, overlay buffers, and live previews
  - **Wheel hotkey open latency:** ~`105–113 ms` window appearance time via global hotkey (`SetWindowPos` + initial frame render)
  - **Installer & portable footprint:** `2,071,552` bytes standalone executable (`998,888` bytes Portable ZIP, `2,811,584` bytes Installer EXE)

*Actual resource usage and latency vary by Windows version, display DPI/resolution, number of cached application icons, and system load.*

## Development

### Prerequisites

- **Windows 10 / 11 (x86_64)**
- **Rust toolchain** configured for GNU static CRT (`x86_64-pc-windows-gnu`, see `.cargo/config.toml`) + MinGW-w64 (`x86_64-w64-mingw32-gcc` and `windres`)
- **Inno Setup 6** (`ISCC.exe`) *(optional — only needed to compile `Orvyn-Setup-V1.exe`)*

### Build, Test & Package

```powershell
# Format & static checks
cargo fmt --check
cargo check

# Run the unit test suite (87 tests)
cargo test

# Build optimized release binary -> target/x86_64-pc-windows-gnu/release/orvyn.exe
cargo build --release

# Build Portable ZIP -> ../Releases/V1/Orvyn-Portable-V1.zip
.\scripts\build-portable.ps1

# Build Windows Installer -> ../Releases/V1/Orvyn-Setup-V1.exe
.\scripts\build-installer.ps1
```

### Project Structure

```text
Orvyn/
├── assets/branding/      # Brand guide, SVG/PNG logo & symbol masters, .ico, .rc, .manifest
├── docs/                 # Packaging guide, architecture, roadmap, and screenshots
├── packaging/            # Portable README and Inno Setup (.iss) installer definition
├── scripts/              # Portable ZIP and Inno Setup build scripts
├── src/
│   ├── main.rs           # Entry point, single-instance forwarding, tray & overlay loop
│   ├── mouse_hook.rs     # Zero-allocation low-level WH_MOUSE_LL hook & fallback queue
│   ├── gesture.rs        # Pure deterministic gesture state machine
│   ├── runtime.rs        # Gesture transition router
│   ├── selection.rs      # Radial layout math & Direction/Pointer hit testing
│   ├── render.rs         # Shared tiny-skia/fontdue wheel renderer
│   ├── actions.rs        # Shortcut parser, SendInput, ShellExecuteW, CreateProcessW
│   ├── config.rs         # Schema v2, validation, backup migration & storage modes
│   ├── hotkeys.rs        # Global RegisterHotKey planner & conflict detector
│   ├── discovery.rs      # Asynchronous Start Menu shortcut scanner
│   ├── icons.rs          # Shell icon extraction, WinHTTP favicons & cache
│   ├── vector_icons.rs   # Embedded monochrome vector paths & brand PNGs
│   ├── monitor.rs        # Multi-monitor work area, PerMonitorV2 DPI & clamping
│   ├── ui_theme.rs       # Shared palettes, buttons, sliders, toggles, ComCtl6 ActCtx
│   ├── dashboard_ui.rs   # Welcome tour & main Dashboard window
│   ├── settings_ui.rs    # 8-section Settings window & live wheel preview
│   └── toast_ui.rs       # Non-blocking layered status toasts
└── tests/fixtures/       # Schema migration and recovery TOML test fixtures
```

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md), [Architecture](docs/development/architecture.md), and the [Roadmap](docs/ROADMAP.md) before opening a pull request.

## License

Orvyn is **free and open-source software** licensed under the **MIT License** — see [LICENSE](LICENSE).

For third-party Rust crate licenses and acknowledgments, see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
