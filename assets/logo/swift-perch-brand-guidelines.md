# Dynamic Perch — Brand & Logo Guidelines

## 1. The Logo
- **Concept ("Swift Perch")**: A minimal circular-arc swift perched above a floating Dynamic Island bar — capturing responsiveness, lightness, and top-edge resting presence.
- **Files**:
  - `assets/logo/swift-perch-symbol.svg` — Primary full-colour symbol for light backgrounds
  - `assets/logo/swift-perch-symbol-dark.svg` — Full-colour symbol for dark surfaces (`#131722`)
  - `assets/logo/swift-perch-small.svg` — Simplified small-size cut (16–24 px icons & favicons)
  - `assets/logo/variants/` — Exported `black`, `white`, `mono`, `square`, `favicon`, `app-icon` SVGs + PNG/ICO web-icon bundle + `site.webmanifest`

## 2. Clear Space
Maintain a minimum clear zone around all sides equal to **1 × perch bar height** (`28` units on the `256` grid, or ~11% of symbol width).

## 3. Minimum Size
| Variant | Screen Minimum | Notes |
| :--- | :--- | :--- |
| Primary Symbol | `24 × 24 px` | Use `swift-perch-symbol.svg` / `swift-perch-symbol-dark.svg` |
| Favicon / Tray | `16 × 16 px` | Use `swift-perch-small.svg` / `favicon-16.png` |

## 4. Colour Palette
| Role | Name | HEX | RGB |
| :--- | :--- | :--- | :--- |
| **Primary (Light BG)** | Sky Cyan | `#0284C7` | `2, 132, 199` |
| **Primary (Dark BG)** | Liquid Glass Ice | `#7CC6FF` | `124, 198, 255` |
| **Dark Anchor** | Midnight Slate | `#131722` | `19, 23, 34` |
| **Perch / Text (Light BG)** | Deep Slate | `#0F172A` | `15, 23, 42` |
| **Perch / Reversed** | Frost White | `#F8FAFC` | `248, 250, 252` |

**Approved combinations:**
- Light backgrounds: `swift-perch-symbol.svg` or `-black.svg`
- Dark backgrounds (`#131722`): `swift-perch-symbol-dark.svg` or `-white.svg`
- App tile / launcher: `-app-icon.svg` (`#131722` squircle tile)

## 5. Don'ts
Do not stretch, rotate, add drop-shadows or unapproved gradients to the SVG masters, invert the eye into a solid dot on dark backgrounds, or shrink the full-detail mark below 24 px (switch to the small-size cut).
