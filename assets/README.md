# Inchception icon

<img src="inchception.svg" width="160" height="160" alt="Inchception official icon">

**A screen within a screen.**

The selected artwork is the matte-black concentric-screen design. It replaces the earlier monitor-and-stand illustration. The center is black, not filled cyan or teal.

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
| Tile and inner screen | #08090B |
| Outer three outlines | #EEEEEE |
| Innermost outline | #00DCE9 |
| Canvas | 64 × 64 units; transparent outside the tile |
| Tile bounds | (0.5, 0.5), 63 × 63; corner radius 9.6 |
| Symbol width | 52.48 units / 64 = 82% measured at stroke centerline |
| Outline side lengths | 52.48, 41.984, 31.488, 20.992 |
| Large-size stroke | 0.8 units (12.8 px at 1024 px) |
| Corners | 0.43-unit radius on outline centerlines |

At small sizes, reinforce the outline thickness to retain contrast: 3.2 units at 16–20 px (three outlines, scales 1 / 0.7 / 0.4); 2.0 at 21–32 px; 1.3 at 33–64 px; 0.8 above 64 px. Keep white outside, cyan inside, black center, and transparent corners.

## Platform integration

- Windows: [build.rs](../build.rs) renders seven antialiased sizes and embeds resource ID 1 into both MSVC GUI and launcher executables. The application loads the resource in its native window class. The ICO is provided separately for shortcuts or artwork use.
- macOS: [macos/MakeIcon.swift](../macos/MakeIcon.swift) generates native iconset images at local build time. [macos/build.sh](../macos/build.sh) runs iconutil to create Inchception.icns; Info.plist declares it as the app icon.
- Keep the SVG master and both local generators visually consistent. The supplied raster artwork is supplementary; neither platform needs it as a build dependency.

Build and test on the target machine only. No hosted compilation, binary release, or GitHub Actions workflow. On Windows, quit both executables before using the manual updater if the launcher icon needs replacing. macOS icon integration has not yet been verified on hardware.
