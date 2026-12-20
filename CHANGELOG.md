# Changelog

All notable changes to **Orvyn** will be documented in this file.

## [2.0.0] — 2026-12-20

Major V2 release bringing unified File Tools, polished native UI, custom HSV Color Picker, upgraded animations, and production reliability improvements.

### Added
- **Unified File Tools:** Integrated `Overview`, `Batch`, `Activity`, `Engines`, and `Preferences` directly inside the main Orvyn window with shared execution API across the radial wheels and UI.
- **Drag-to-Wheel Workflows:** `Shift + Drag` (Convert) and `Ctrl + Shift + Drag` (Edit) Explorer radial wheels sharing the active workspace/global accent color.
- **Native Custom HSV Color Picker:** Replaced the Windows `ChooseColorW` dialog with an Orvyn-native modal featuring SV square, Hue slider, hex/RGB readout, quick presets, and full modal isolation.
- **Entrance Animations:** Added distinct `Orbit` and `Fade` styles alongside refined `Bloom`, `Sweep`, `Cascade`, `Pop`, and `None`, presented in a visual card-grid selector with mini motion previews and `Replay Preview`.
- **FFmpeg Installation Experience:** Verified `winget` detection and install flow (`Gyan.FFmpeg`) with `ffmpeg -version` verification, status feedback, and official download link fallback.
- **Custom Trigger Recording:** Streamlined `Input & Shortcuts` around `Middle Mouse` (default), `Shift + Right Hold`, and a guided `Custom Trigger` recorder for optional mouse side buttons.
- **Error Diagnostics & Guidance:** Multi-line wrapped error summaries with dynamic card heights, expandable technical diagnostics, `Copy Details` clipboard action, and `Open Windows Security` guidance for Controlled Folder Access blocks.
- **Reusable QA Skill:** Added `.agents/skills/orvyn-ui-ux-qa/SKILL.md` executable UI/UX audit workflow.

### Fixed
- **Activity Banner Lifecycle:** Transient status banners auto-dismiss after 3.8–4.8s via a one-shot Win32 timer, replace older banners cleanly, include a dismiss button, and clear on page navigation.
- **Horizontal Error Overflow:** Replaced single-line shrunk error text with constant-size word-wrapped rendering (`wrap_lines` / `draw_wrapped_left` / `draw_ellipsis_left`).
- **Ctrl + Shift + Drag Wheel Accent:** Removed hardcoded orange override so both drag wheels respect the active workspace/global accent.
- **File Tools Sidebar Icon & Naming:** Added custom `"file_tools"` dual-card conversion vector icon and updated remaining `"File Tools Studio"` labels to `"File Tools"`.
- **Settings Row Consistency:** Rebuilt File Tools Preferences rows and Input compatibility toggle with consistent row containers, aligned controls, and comfortable hitboxes.

### Verified
- 114 unit and integration tests passing.

## [1.0.0] — 2026-12-16

First public production release of **Orvyn**.

### Fixed
- **Native File Picker Crash:** Deferred `GetOpenFileNameW` calls in `settings_ui.rs` until after releasing the `STATE` `RefCell` borrow, preventing re-entrancy panics during modal dialog message loops.
- **Foreground Focus Preservation:** Saved and restored the previous foreground window (`prev_foreground`) around interactive wheel/submenu sessions so `SendInput` keyboard shortcuts reliably execute in Notepad, Explorer, browsers, and other target apps.
- **`Alt + F4` Overlay Lifecycle:** Handled `WM_CLOSE` and `Alt + F4` in `overlay_proc` by hiding the radial overlay cleanly rather than destroying its `HWND`, plus added `ensure_overlay_window()` recovery.
- **Shortcut Recorder:** Switched modifier detection to synchronous message-time `GetKeyState`, suppressed `WM_SYSCOMMAND (SC_KEYMENU)` and `WM_CHAR`/`WM_SYSCHAR` during capture, suspended `RegisterHotKey` while recording (`WM_SETTINGS_RECORDING_STATE`), and handled `WM_KILLFOCUS` cleanly with clear explanation for Windows-reserved combinations (`Ctrl + Shift + Esc`, `Win + L`).
- **`Ctrl + Backspace` & Text Editing:** Subclassed all Settings `EDIT` controls (`edit_subclass_proc`) to support `Ctrl + Backspace` word deletion, `Ctrl + A`, `Tab`/`Shift+Tab`, and `Escape`, while filtering `0x7F` / control characters.
- **Settings UI Layout & Flicker:** Fixed overlapping controls and spacing in **Wheel & Slices** (icon mode preview/description strip, shortcut hint, icon picker grid spacing), added `WS_CLIPCHILDREN`, handled `WM_ERASEBKGND`, and avoided redundant `MoveWindow`/`ShowWindow` calls in `place_edit`.

### Added
- **Windows Native URI Schemes:** Extended URL validation and execution (`validate_action_url`) to support legitimate Windows and desktop app URI schemes (such as `ms-settings:bluetooth`, `ms-screenclip:`, `windowsdefender:`, `vscode:`, `obsidian:`, `mailto:`) alongside `http://` and `https://`.
- **Workspace Activation & Confirmation:** Selecting, creating, or duplicating a workspace in Settings activates it in the draft, displays an `Active` badge, adds `<` / `>` workspace switchers in **Wheel & Slices**, and provides toast/status confirmations on workspace switches.
- **Keyboard Accessibility:** Added logical `Tab` / `Shift + Tab` navigation, visible accent focus rings, `Enter` / `Space` activation, arrow-key navigation, and `Escape` handling across Settings and Dashboard/Tour.
- **Slice Auto-Focus & Icon Mode Feedback:** Adding a slice or folder automatically scrolls it into view and focuses/selects its label field; icon modes now display a live resolved icon preview, mode description, and missing/invalid custom icon diagnostics.
- **6-Step Guided Tour & Categorized Shortcut Suggestions:** Replaced the static welcome screen with an interactive 6-step Guided Tour (`Previous`, `Next`, `Skip / Finish`), reorganized **About & Help**, cleaned up the tray menu (removed obsolete `"Open settings file"`), and added categorized shortcut suggestions (`Editing`, `Window`, `Nav`, `System`) in **Actions & Apps**.
- **87 automated unit tests** passing in both parallel and single-threaded runs.

## [0.2.0] — 2026-12-16

### Fixed
- **Settings Close Lifecycle:** Fixed a `RefCell` re-entrancy panic when `DestroyWindow` dispatched `WM_DESTROY` synchronously while `STATE` was borrowed in `settings_ui.rs` (and similar `destroy_*_window` helpers in `dashboard_ui.rs` and `toast_ui.rs`), ensuring closing Settings never terminates Orvyn.
- **Dangling Icon Reference in Live Preview:** Fixed an `unsafe` dangling pointer in `draw_live_preview_card` when the slice count exceeded the resolved preview icon count (e.g. after adding a new folder and saving).
- **Nested Folder Editor:** Fixed `SliceRow` shadowing `SliceEnterFolder` hitboxes so `Open >` opens folders reliably, added an `Open Folder >` button in the tile editor, and added `< Back` + `Root` breadcrumb navigation.
- **Shortcut Recorder:** Handled `WM_SYSKEYDOWN` / `WM_KEYUP` / `WM_SYSKEYUP`, ignored auto-repeats, focused the parent Settings window on Record, hid the underlying `EDIT` control during capture, added live modifier preview (`Ctrl + Shift + ...`), and supported `Esc` cancellation.
- **Sidebar Hover Leakage:** Separated Home quick-navigation hit targets (`Hit::QuickNav`) from sidebar navigation (`Hit::Nav`), added `TrackMouseEvent` (`TME_LEAVE`) hover clearing, and clipped body hitboxes to the content viewport.
- **Appearance Live Preview Overlap:** Moved `Appearance`'s `Live Wheel Preview` card into the scrollable body beside the theme and geometry cards so scrolling down to `Labels, Motion & Center Hub` never covers `Show Labels`, `Reduced Motion`, or `Center Hub Action` controls.
- **Parallel Test Isolation:** Fixed `config::tests::temp_dir` directory collisions across parallel runs by using nanosecond-scoped `fs::create_dir` creation loops; added unit verification for custom `.png` file icon resolution and decoding (**85 automated unit tests** passing in both parallel and single-threaded runs).

### Changed
- **Default Mouse Trigger:** Changed the default mouse trigger to **Middle Mouse Button** (`Trigger::Middle`) and redesigned `Input & Shortcuts` with a **Custom Trigger** panel (`XButton1`, `XButton2`, interactive Test Trigger pad, and explicit limitation notes) plus contextual `i` help descriptions.
- **Scoped Reset:** Scoped the Settings `Reset Section` button to only reset the active section (with unsaved-changes confirmation), and placed full **Restore All Defaults...** in `System & Startup -> Advanced` with explicit confirmation.
- **Dashboard & About:** Added real-time Orvyn process RAM measurement (`GetProcessMemoryInfo`), active theme and mode summary, and tasteful developer attribution (**Created by Furqan** + clickable GitHub link).

## [0.1.0] — 2026-12-16

First public open-source release of **Orvyn**.

### Added
- **Icon-first radial wheel:** Floating rounded icon tiles with dynamic radius/spacing, smoothstep radial scrim, outside floating label pills, hover/selection transitions, and reduced-motion support.
- **Nested radial folders & customizable center hub:** Multi-level radial submenus (`NavLevel` stack) with `Back`/`Cancel`/`WorkspacePicker`/action center hub options and `Backspace`/`Esc`/arrow keyboard navigation.
- **Multiple workspaces:** Built-in *General*, *Gaming*, *Work*, and *Streaming* presets with workspace-specific icons, accent colors, sizes, optional hotkeys, scroll cycling, `1–9` shortcuts while open, and in-wheel Workspace Picker.
- **Cohesive icon system:** Embedded library of monochrome vector icons, asynchronous Windows `.exe`/`.lnk` Shell icon extraction cache, and WinHTTP website favicon retrieval with automatic/native/vector/custom icon modes.
- **First-launch Welcome & Dashboard:** Guided onboarding, running status & hook diagnostics, quick workspace switcher, live wheel preview, autostart toggle, and tray-on-close lifecycle.
- **8-section Settings window:** Searchable sidebar (`Ctrl+F`), drag-and-drop slice reordering, inline folder drill-down, shortcut recorder, Start Menu app discovery, live wheel preview, inline validation, and dark/light themes.
- **Portable & Windows Installer distributions:** Self-contained `Orvyn-Portable-v0.1.0.zip` (`<exe_dir>/data/`) and per-user Inno Setup 6 `Orvyn-Setup-v0.1.0.exe` (`%APPDATA%\Orvyn\` with automatic `%APPDATA%\RadialWheel\` migration).
- **81 automated unit tests** covering gesture timing, hook safety, radial geometry/no-overlap checks, schema v2 migration/recovery, hotkey conflict detection, and storage isolation.
