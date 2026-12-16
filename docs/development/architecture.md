# Orvyn Architecture

## 1. High-Level Design

Orvyn is a single-process, native Rust Win32 application (`#![windows_subsystem = "windows"]`).
- **One UI/message-loop thread** owns all `HWND`s (`ctl`, `overlay`, `dashboard`, `settings`, `toast`), GDI `Dib` resources, `tiny-skia` `Pixmap` buffers, `fontdue` `TextEngine`, and `App` state.
- **Global `WH_MOUSE_LL` hook** runs on the message-loop thread's hook callback and is strictly bounded: it checks atomics, filters `LLMHF_INJECTED` / `MAGIC`, mints a monotonic `u64` token, and posts `WM_HOOK_DOWN` / `WM_HOOK_MOVE` / `WM_HOOK_UP` via `PostMessageW`.
- **Background worker threads** are spawned only on-demand for action execution (`actions::execute_action`), Start Menu app discovery (`discovery::discover_installed_apps`), and lazy shell icon / WinHTTP favicon extraction (`icons::resolve_slice_icons`), notifying the UI thread via `WM_ACTION_ERROR` / `WM_APPS_DISCOVERED` / `WM_ICONS_READY`.
- **Idle cost:** Zero polling timers when `GesturePhase::Idle` and no interactive wheel is open. A 16 ms `WM_TIMER` runs only while a gesture is `Pending`, `Visible`, or `Closing` (or `interactive_open`).

## 2. Module Map (`src/`)

| Module | Responsibility |
|---|---|
| `main.rs` | Entry point, `--portable` / `--welcome` / `--dashboard` / `--settings` flags, single-instance mutex (`Local\OrvynSingleInstance`), Per-Monitor V2 DPI setup, `ctl_proc` & interactive `overlay_proc`, `App` state, nested `NavLevel` stack, workspace picker, keyboard nav (`1-9`, `Esc`, `Backspace`), tray icon/menu + `Open Orvyn`, autostart registry (`HKCU\...\Run`), `App::shutdown()`. |
| `config.rs` | `ConfigV1` (`schema_version = 2`), recursive `WheelSlice.children` folders, `CenterAction`, `WorkspaceSwitchMode`, `IconMode`, `IconRef::Favicon`, `StorageKind` (`Portable` vs `Installed` with writability fallback), legacy & v1 -> v2 migration, `validate()` diagnostics, atomic persistence + `.bak` + readback verification. |
| `gesture.rs` | Pure `Reducer` state machine (`Idle` -> `Pending` -> `Visible` -> `Closing`), hold/flick threshold checks, double-click tracking, token-scoped cancellation. |
| `mouse_hook.rs` | RAII `MouseHook` (`UnhookWindowsHookEx` on `Drop`), `WH_MOUSE_LL` `hook_proc`, atomic active state, single-slot emergency `Up` fallback (`UP_PENDING`), shutdown latching. |
| `runtime.rs` | `EffectRouter` translating `gesture::Transition` into one-shot `RuntimeCommand`s with high-water token monotonicity. |
| `selection.rs` | Dynamic `compute_radial_layout`, `label_placement`, `hit_test_tiles` (`Direction` and `Pointer` modes + center hub hit-test). |
| `hotkeys.rs` | `HotkeyManager` (`RegisterHotKey` / `UnregisterHotKey`) with duplicate-chord conflict detection and OS registration error reporting. |
| `monitor.rs` | Per-monitor DPI (`GetDpiForMonitor`), cursor-preserving `clamp_wheel_center` using `rcWork`, `FullscreenPolicy` (`Allow`, `SuppressFullscreen`, `SuppressGames`). |
| `actions.rs` | Strict `parse_shortcut`, `SendInput` chord execution, safe `CreateProcessW` launching with `CommandLineToArgvW` quoting, `ShellExecuteW` for `OpenTarget`/`Url`, `execute_center_action`, `replay_click` tagged with `MAGIC` (`0x5257_4C31`). |
| `discovery.rs` | On-demand Start Menu `.lnk`/`.exe` discovery (`discover_installed_apps`). |
| `vector_icons.rs` | Compact embedded monochrome `tiny-skia` vector icon library (35 icons + search metadata + smart action fallback) and embedded Orvyn PNG brand assets (`orvyn-logo-dark.png`, `orvyn-logo-light.png`, `orvyn-app-icon-256.png`). |
| `icons.rs` | Asynchronous icon resolver supporting `Auto` / `Native` / `Vector` / `Custom`, shell icon extraction, native PNG loading, WinHTTP website favicon fetching, and bounded memory + disk cache (`icon_cache/`). |
| `render.rs` | Shared `tiny-skia` + `fontdue` floating-tile wheel renderer (`draw`) used identically by the live overlay, Welcome/Dashboard preview, and Settings live preview; `frost()` blur; `tray_icon_pixels()`. |
| `ui_theme.rs` | Shared double-buffered custom Win32 UI palette, DWM dark titlebar helper, cards, buttons, toggles, sliders, segmented controls, color swatches, and native file chooser. |
| `toast_ui.rs` | Non-blocking layered floating toast notification pill (`Info`, `Success`, `Warning`, `Error`). |
| `dashboard_ui.rs` | First-launch Welcome onboarding window and Main Dashboard window with live interactive wheel preview, workspace selection, startup toggles, diagnostics, and minimize-to-tray lifecycle. |
| `settings_ui.rs` | Custom-styled resizable Win32 Settings window with searchable 8-section sidebar, drag-and-drop slice reordering, nested folder drill-down editor, searchable icon picker, shortcut recorder, Start Menu app discovery, inline validation, and live wheel preview. |

## 3. Configuration & Storage Modes

- **Portable Mode:** Triggered by `--portable`, `ORVYN_PORTABLE=1`, `portable.flag`, `portable.txt`, `.portable`, or sibling `data/` directory beside `orvyn.exe`. Stores `config.toml` and `icon_cache/` in `<exe_dir>/data/`. Falls back to `%APPDATA%\Orvyn\` with a warning if read-only.
- **Installed Mode:** Stores `config.toml` and `icon_cache/` in `%APPDATA%\Orvyn\`. Migrates `%APPDATA%\RadialWheel\config.toml` on first launch if destination does not exist.
- **Schema Evolution:** Legacy -> v2 and v1 -> v2 migrate atomically after backing up original bytes (`.toml.bak`). Future schemas (`> 2`) load read-only defaults without modifying disk.
