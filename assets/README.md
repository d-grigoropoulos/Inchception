# Inchception icon

<img src="inchception.svg" width="160" height="160" alt="Inchception official icon">

**A screen within a screen.**

The approved artwork is the charcoal-to-black diagonal-gradient version of the concentric-screen icon. It retains the original four square outlines and 76% symbol coverage relative to the background tile. The background contains no teal glow: cyan is reserved for the innermost outline. The vector master is a clean recreation of the approved visual concept, not a tracing of the raster preview.

## Artwork

| File | Purpose |
| --- | --- |
| [inchception.svg](inchception.svg) | Editable 64-unit vector master; primary reference |
| [inchception.png](inchception.png) | 1024 × 1024 transparent raster master |
| [inchception.ico](inchception.ico) | Windows multi-size icon (16, 20, 24, 32, 48, 64, 256 px) |

The raster files are design assets, not built application executables.

## Design specification

| Element | Value |
| --- | --- |
| Background gradient | #34383E (top-left) → #08090B (bottom-right) |
| Gradient geometry | Linear in sRGB, (0,0) → (64,64); same gradient beneath all outlines |
| Outer three outlines | #EEEEEE |
| Innermost outline | #00DCE9 |
| Canvas | 64 × 64 units; transparent outside the tile |
| Tile bounds | (0.5, 0.5), 63 × 63; corner radius 9.6 |
| Symbol width | 47.88 units / 63 = 76% measured at stroke centerline |
| Outline side lengths | 47.88, 38.304, 28.728, 19.152 |
| Large-size stroke | 0.8 units (12.8 px at 1024 px) |
| Corners | 0.43-unit radius on outline centerlines |

At small sizes, reinforce the outline thickness to retain contrast: 3.2 units at 16–20 px (three outlines, scales 1 / 0.7 / 0.4); 2.0 at 21–32 px; 1.3 at 33–64 px; 0.8 above 64 px. Keep the three outer outlines white, innermost cyan, diagonal charcoal background and transparent corners.

## Platform integration

- Windows: [build.rs](../build.rs) renders seven antialiased sizes and embeds resource ID 1 into both MSVC GUI and launcher executables. The application loads the resource in its native window class. The ICO is provided separately for shortcuts or artwork use.
- macOS: [macos/MakeIcon.swift](../macos/MakeIcon.swift) generates native iconset images at local build time. [macos/build.sh](../macos/build.sh) runs iconutil to create Inchception.icns; Info.plist declares it as the app icon.
- Keep the SVG master and both local generators visually consistent. The supplied raster artwork is supplementary; neither platform needs it as a build dependency.

Build and test on the target machine only. No hosted compilation, binary release, or GitHub Actions workflow. On Windows, quit both executables before using the manual updater if the launcher icon needs replacing. macOS icon integration has not yet been verified on hardware.

### macOS optical padding

The Mac iconset centers the complete approved artwork within 84% of its canvas, leaving 8% transparent margin on each side before the existing tile inset. The original outline ratios, corner radii and gradient are unchanged. The macOS outer padding is independent of the internal symbol coverage. Dock appearance requires local verification.

### Approved internal margin (2026-12-11)

The owner approved 76% symbol coverage relative to the 63-unit tile (47.88-unit outer square centerline, 7.16-unit clear margin per side at full-size stroke width, or 11.37% of the tile). The charcoal gradient, 0.8-unit full-size stroke, nested ratios and optical small-size treatments remain unchanged. This is an application-specific preference, not an Apple or Canon universal standard. Native builds and visual checks remain local.
