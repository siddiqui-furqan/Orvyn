# Third-Party Notices — Orvyn V2

Orvyn is licensed under the **MIT License** (`LICENSE`). It links only permissively licensed Rust crates and interacts with optional external tools as separate child processes.

## Bundled Fonts
- **General Sans** (Regular, Medium, Semibold, Bold)
  - License: **Fontshare Free Font License (FFL-2.0)** (`assets/fonts/GeneralSans-FFL.txt`)
- **Manrope** (Regular, Medium, SemiBold, Bold)
  - Copyright © 2018 The Manrope Project Authors (Mikhail Sharanda)
  - License: **SIL Open Font License 1.1** (`assets/fonts/Manrope-OFL.txt`)

## Direct Rust Dependencies (linked into `orvyn.exe`)
| Crate | Version | License |
| :--- | :--- | :--- |
| `fontdue` | `0.9` | `MIT OR Apache-2.0 OR Zlib` |
| `image` | `0.25` | `MIT OR Apache-2.0` |
| `lopdf` | `0.34` | `MIT` |
| `serde` | `1` | `MIT OR Apache-2.0` |
| `tiny-skia` | `0.11` | `BSD-3-Clause` |
| `toml` | `0.8` | `MIT OR Apache-2.0` |
| `windows` | `0.58` | `MIT OR Apache-2.0` |
| `windows-core` | `0.58` | `MIT OR Apache-2.0` |
| `zip` | `2` | `MIT` |

## Optional / Bundled External Engines (separate binaries, never linked)
- **7-Zip** (`7z.exe`, `7z.dll`) — GNU LGPL + unRAR restriction (<https://www.7-zip.org/>)
  - Bundled in the portable/installer builds when available locally; invoked strictly as a separate process.
- **FFmpeg** (`ffmpeg.exe`) — GPL-3.0 / LGPL-2.1 depending on build (<https://ffmpeg.org/>)
  - Not bundled. Optional separate installation via `winget` (`Gyan.FFmpeg`) or placed manually inside `data/file_tools/engines/media-ffmpeg/`.

## Branding & Icons
- The Orvyn symbol, wordmark, `.ico` exports, and embedded monochrome UI vector icons are original project assets.
- Application icons (`.exe` / `.lnk`) and website favicons are resolved dynamically on the user's machine.
