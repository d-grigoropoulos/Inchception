# Shared interface design

Inchception takes its visual direction from Apple system utilities: clear typography, neutral backgrounds, generous spacing, restrained emphasis, and minimal decoration. Keep native window chrome and platform accessibility, keyboard navigation, and system colors.

## Common organization

- Header: Inchception / A screen within a screen.
- Workspace (left): physical display, workspace size, save as default, preview, workspace activation, matte controls and current status.
- Applications (right): live list with readable names, refresh, fitting and restoration where implemented.
- Advanced display settings: calibration on Windows, Accessibility permission and display selection on macOS.
- Status area: explicit feedback and errors. Restore always remains available during active modes.

Use platform-native fonts (Segoe UI on Windows, system font on Mac), shared icon and terminology. Use cyan #00dce9 for brand artwork and future graphical previews, not as the sole indicator of state. No fake macOS titlebar on Windows.

## Incremental implementation

Both adapters follow the same layout contract, but render native controls. This is not a shared renderer or complete feature parity. Windows remains the reference for local behavior testing; macOS currently lists running applications for reference and confines the focused window only. Its resolution presets, single-window fitting, calibration and virtual maximize are future parity work. Windows retains all existing functionality. The graphical preview, collapsible advanced settings, refined app icons and full visual theme are future refinements after local validation. All builds and UI testing remain local.

## Implemented visual pass

Windows now paints rounded native settings cards, owner-drawn native buttons (with keyboard focus cues and system colors), and a scaled black/cyan monitor preview computed by the same geometry used for fitting. Advanced calibration controls are collapsed by default; expansion resizes the panel. Keep native input controls and the application list, including stable window identity. The Mac version uses the same composition and native AppKit controls. The app list still has platform-specific functionality and per-window app icons are not implemented. Local acceptance required.
