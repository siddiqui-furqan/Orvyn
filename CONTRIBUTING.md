# Contributing to Orvyn

Thank you for helping improve Orvyn!

## Project Principles

- **Native and lightweight:** Orvyn is written in pure Rust against native Win32 APIs (`tiny-skia` + `fontdue`). Please do not introduce WebView, Electron, Node.js, or external helper daemons.
- **Keep input hooks safe:** The low-level `WH_MOUSE_LL` callback (`src/mouse_hook.rs`) must never block, allocate heap memory, or acquire mutexes.
- **Protect user configuration:** Schema updates in `src/config.rs` must validate cleanly, preserve backups during migration, and keep Portable (`<exe_dir>/data/`) and Installed (`%APPDATA%\Orvyn\`) storage isolated.
- **Permissive clean-room code only:** Ensure all contributions and new dependencies are compatible with Orvyn's MIT License. Do not copy GPL/copyleft source code or third-party proprietary assets.

## Setting Up Locally

1. Install **Rust** with the `x86_64-pc-windows-gnu` target and **MinGW-w64** (`x86_64-w64-mingw32-gcc` and `windres` in `PATH`).
2. Clone your fork and run checks:

```powershell
cargo fmt --check
cargo check
cargo test
cargo build --release
```

3. *(Optional)* Install **Inno Setup 6** if modifying installer packaging (`.\scripts\build-installer.ps1`).

## Submitting Changes

1. Create a focused branch for your fix or feature.
2. Add or update unit tests (especially for gesture state transitions, selection geometry, or config parsing/migration).
3. Run `cargo fmt`, `cargo fmt --check`, `cargo check`, and `cargo test`, and test UI changes live on Windows where applicable.
4. Open a Pull Request describing what changed, why, and how it was verified.
