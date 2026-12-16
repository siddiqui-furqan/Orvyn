# Orvyn Brand Asset Guide

**Concept:** Origami Orbit Vertex  
**Package:** `Orvyn-Brand-Assets`

---

## 1. Color Palette

| Role | Hex | Usage |
|---|---|---|
| Primary Accent | `#2563EB` | Standalone brand symbol (`orvyn-symbol.svg`) and light-mode highlights |
| Dark-Surface Accent | `#3B82F6` | Symbol inside dark application icon (`orvyn-app-icon.svg`) |
| Dark Icon Background | `#090D16` | Rounded-square app icon container (`rx="52"` on `224×224` rect) |
| Primary Dark Ink | `#111827` | Light-surface wordmark and horizontal logo (`orvyn-logo-light`) |
| White | `#FFFFFF` | Dark-surface monochrome symbol and horizontal logo (`orvyn-logo-dark`) |
| Monochrome Black | `#000000` | Single-color print / stencil mark (`orvyn-symbol-mono-black.svg`) |

---

## 2. Typography

- **Primary Font:** `Plus Jakarta Sans` (Bold, weight `700`, tracking `-2.5` at 88–92px SVG scale)
- **Fallbacks:** `'Inter'`, `'Segoe UI'`, `sans-serif`
- **Editable vs. Outlined SVGs:**
  - `orvyn-wordmark.svg`, `orvyn-logo-light.svg`, `orvyn-logo-dark.svg` preserve editable `<text>` elements.
  - `orvyn-wordmark-outlined.svg`, `orvyn-logo-light-outlined.svg`, `orvyn-logo-dark-outlined.svg` convert the wordmark to font-independent `<path>` vector outlines (outlined from `Segoe UI Bold` fallback so they render identically on any system without requiring installed fonts).

---

## 3. File Inventory & Usage

### `SVG/` (Pure Vector Masters)
- `orvyn-symbol.svg` — Primary Electric Cobalt (`#2563EB`) Origami Orbit Vertex mark (`256×256`).
- `orvyn-symbol-mono-black.svg` — Pure black (`#000000`) monochrome mark (`256×256`).
- `orvyn-symbol-mono-white.svg` — Pure white (`#FFFFFF`) monochrome mark (`256×256`).
- `orvyn-app-icon.svg` — Dark rounded-square (`#090D16`) with `#3B82F6` symbol (`256×256`).
- `orvyn-wordmark.svg` / `orvyn-wordmark-outlined.svg` — Standalone wordmark (`420×120`).
- `orvyn-logo-light.svg` / `orvyn-logo-light-outlined.svg` — Horizontal lockup for light backgrounds (`640×180`).
- `orvyn-logo-dark.svg` / `orvyn-logo-dark-outlined.svg` — Horizontal lockup for dark backgrounds (`640×180`).

### `PNG/` (Transparent RGBA Exports)
- `orvyn-symbol-{16,24,32,48,256}.png` — Transparent symbol exports at standard UI/tray/hi-res sizes.
- `orvyn-app-icon-{32,48,256}.png` — Dark rounded-square app icon exports.
- `orvyn-logo-light.png` / `orvyn-logo-dark.png` — `640×180` transparent horizontal lockups.

### `Windows/`
- `orvyn.ico` — Multi-resolution Windows icon embedding `16×16`, `24×24`, `32×32`, `48×48`, and `256×256` RGBA frames.
