# Third-Party Notices

Orvyn is licensed under the MIT License (`LICENSE`). It links only permissively licensed Rust crates and uses built-in Windows system APIs and system fonts at runtime.

## Direct Rust Dependencies

| Crate | Version | License |
| :--- | :--- | :--- |
| `fontdue` | `0.9.5` | `MIT OR Apache-2.0 OR Zlib` |
| `serde` | `1.0.230` | `MIT OR Apache-2.0` |
| `tiny-skia` | `0.11.4` | `BSD-3-Clause` |
| `toml` | `0.8.23` | `MIT OR Apache-2.0` |
| `windows` | `0.58.0` | `MIT OR Apache-2.0` |

## Notable Transitive Crate Licenses

From `cargo metadata --locked` across the complete dependency graph:

- **`BSD-3-Clause`**: `tiny-skia`, `tiny-skia-path`
- **`BSD-2-Clause`**: `arrayref`
- **`Zlib`**: `foldhash`, `zlib-rs` (plus dual/multi-licensed `bytemuck`, `fontdue`, `miniz_oxide`)
- **`0BSD OR MIT OR Apache-2.0`**: `adler2`
- **`Unlicense OR MIT`**: `memchr`
- **`(MIT OR Apache-2.0) AND Unicode-3.0`**: `unicode-ident`
- **`MIT` / `MIT OR Apache-2.0`**: `allocator-api2`, `arrayvec`, `bitflags`, `cfg-if`, `core_maths`, `crc32fast`, `equivalent`, `fdeflate`, `flate2`, `hashbrown`, `indexmap`, `libm`, `log`, `png`, `proc-macro2`, `quote`, `serde_core`, `serde_derive`, `serde_spanned`, `simd-adler32`, `strict-num`, `syn`, `toml_datetime`, `toml_edit`, `toml_write`, `ttf-parser`, `windows-*`, `winnow`

## Fonts, Icons, and Branding Assets

- **System Fonts:** Orvyn does not bundle font binaries; it reads existing system fonts (`seguisb.ttf`, `segoeui.ttf`, `arial.ttf`) from `%WINDIR%\Fonts` at runtime.
- **Branding & Vector Icons:** The Orvyn symbol, wordmark, `.ico` frame exports, and embedded monochrome UI vector paths are original project assets. Website favicons and `.exe`/`.lnk` Shell icons are resolved dynamically from websites or installed Windows programs on the user's machine.
