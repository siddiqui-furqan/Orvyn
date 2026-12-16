# Orvyn Product Roadmap

This roadmap outlines what is already shipped in **Orvyn v1.0.0** and areas being considered for future releases.

## Implemented (`v1.0.0`)

- **Core Native Engine:** Single-process Rust + Win32 implementation with zero-allocation `WH_MOUSE_LL` trigger hook, deterministic gesture state machine, and Per-Monitor V2 DPI support.
- **Icon-First Radial Wheel:** Floating circular icon tiles, dynamic radius/spacing, smoothstep backdrop scrim, Direction & Pointer selection modes, reduced-motion support, and outside floating label pills.
- **Nested Folders & Center Actions:** Multi-level radial folders (up to 4 levels deep), customizable center hub action (`Cancel`, `None`, `WorkspacePicker`, `Shortcut`, `Launch`, `OpenTarget`, `Url`), and keyboard navigation.
- **Workspaces & Global Hotkeys:** Multiple independent workspaces (*General*, *Gaming*, *Work*, *Streaming*, plus custom workspaces), per-workspace accents/icons/sizes, number shortcuts (`1–9` while open), scroll-wheel cycling, and `RegisterHotKey` integration.
- **Icon System:** Embedded monochrome vector icon library, asynchronous `.exe`/`.lnk` Shell icon extraction cache, WinHTTP website favicon retrieval, and `Auto`/`Native`/`Vector`/`Custom` icon modes.
- **Onboarding, Dashboard & Settings:** First-launch Welcome screen, system-tray Dashboard, and 8-section Settings window with searchable sidebar (`Ctrl+F`), drag-and-drop slice reordering, shortcut recorder, Start Menu app discovery, inline validation, and shared live wheel preview.
- **Distributions:** Standalone Portable ZIP (`Orvyn-Portable-V1.zip`) and per-user Windows Installer (`Orvyn-Setup-V1.exe`) with isolated storage and legacy `%APPDATA%\RadialWheel\` migration.

## Planned / Under Consideration

- **Additional Triggers & Modifiers:** Optional keyboard-modifier + mouse-click triggers and per-application workspace auto-switching rules.
- **Mixed-DPI & Multi-Monitor Refinement:** Automated multi-monitor verification and smoother cross-monitor overlay repositioning.
- **Localization & Accessibility:** Screen-reader metadata improvements and community translations.
- **Winget / Package Manager Manifest:** Publishing official package manifests once GitHub releases are live.

Want to suggest an improvement or vote on priorities? Open a [Feature Request](../.github/ISSUE_TEMPLATE/feature_request.md).
