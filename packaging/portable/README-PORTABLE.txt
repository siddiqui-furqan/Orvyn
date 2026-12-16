Orvyn Portable Edition (V1 / v1.0.0)
================================

Quick Start:
1. Double-click `orvyn.exe` to start Orvyn.
2. On your first launch, the Orvyn Welcome window explains the mouse trigger
   and lets you pick a starting workspace.
3. Hold your mouse trigger button (default: Middle Mouse Button),
   aim toward any floating tile, and release to run it.
   A quick tap still performs a normal click.

Portable Data & Configuration:
- Because `portable.flag` and `data/` sit beside `orvyn.exe`, Orvyn stores
  `config.toml` and `icon_cache/` inside `Orvyn-Portable/data/`.
- Moving the entire `Orvyn-Portable/` folder preserves all your workspaces,
  slices, and cached icons.
- No installer, administrator rights, or registry entries are required.
  (Autostart is never registered unless you explicitly enable it.)
- If `Orvyn-Portable/data/` is on a read-only drive, Orvyn automatically falls
  back to `%APPDATA%\Orvyn\` and displays a warning notice.

Keyboard & Wheel Controls:
- 1 - 9 (while wheel open): Quick-switch workspaces
- Scroll Wheel (while wheel open): Cycle workspaces
- Backspace / Center Hub: Return to parent folder or cancel
- Esc / Right-Click: Close wheel
