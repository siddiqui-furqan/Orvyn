# Packaging & Distribution Guide

Orvyn supports two explicit distribution modes without mixing configuration directories.

## 1. Portable Edition (`Orvyn-Portable-V1.zip`)

Run from the project root:

```powershell
.\scripts\build-portable.ps1
```

Outputs:
- `Releases/V1/Orvyn-Portable/`
- `Releases/V1/Orvyn-Portable-V1.zip`

Portable behavior:
- Activated when `portable.flag` (or `portable.txt`, `.portable`, `data/` directory, `--portable` flag, or `ORVYN_PORTABLE=1`) is present next to `orvyn.exe`.
- Stores `config.toml` and `icon_cache/` inside `Orvyn-Portable/data/`.
- Does not write to `%APPDATA%` unless the portable `data/` directory is read-only (in which case Orvyn falls back to `%APPDATA%\Orvyn\` and displays a warning toast + System & Startup diagnostic).

## 2. Windows Installer (`Orvyn-Setup-V1.exe`)

Requirements:
- Install **Inno Setup 6** (`ISCC.exe`).

Build:

```powershell
.\scripts\build-installer.ps1
```

Installer highlights (`packaging/installer/Orvyn.iss`):
- Per-user install by default (`{localappdata}\Programs\Orvyn`), no administrator elevation required.
- Embedded `orvyn.ico`, Start Menu shortcuts, optional Desktop icon, optional Windows startup opt-in.
- Clean upgrades: `config.toml` lives in `%APPDATA%\Orvyn\` and is never overwritten by the installer.
- Legacy `%APPDATA%\RadialWheel\config.toml` is automatically migrated on first run in Installed mode.
