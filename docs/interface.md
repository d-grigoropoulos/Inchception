# Shared interface design

Focal takes its visual direction from Apple system utilities: clear typography, neutral backgrounds, generous spacing, restrained emphasis, and minimal decoration. Keep native window chrome and platform accessibility, keyboard navigation, and system colors.

## Common organization

- Header: Focal / A screen within a screen.
- Workspace (left): physical display, workspace size, save as default, preview, workspace activation, matte controls and current status.
- Applications (right): live list with readable names, refresh, fitting and restoration where implemented.
- Advanced display settings: calibration on Windows, Accessibility permission and display selection on macOS.
- Status area: explicit feedback and errors. Restore always remains available during active modes.

Use platform-native fonts (Segoe UI on Windows, system font on Mac), shared icon and terminology. Use cyan #00dce9 for brand artwork and future graphical previews, not as the sole indicator of state. No fake macOS titlebar on Windows.

## Incremental implementation

Both adapters follow the same layout contract, but render native controls. This is not a shared renderer or complete feature parity. Windows remains the reference for local behavior testing; macOS currently lists running applications for reference and confines the focused window only. Its resolution presets, single-window fitting, calibration and virtual maximize are future parity work. Windows retains all existing functionality. The graphical preview, collapsible advanced settings, refined app icons and full visual theme are future refinements after local validation. All builds and UI testing remain local.

## Implemented visual pass

Windows now paints rounded native settings cards, owner-drawn native buttons (with keyboard focus cues and system colors), and a scaled black/cyan monitor preview computed by the same geometry used for fitting. Advanced calibration controls are collapsed by default; expansion resizes the panel. Keep native input controls and the application list, including stable window identity. The Mac version uses the same composition and native AppKit controls. The app list still has platform-specific functionality and per-window app icons are not implemented. Local acceptance required.

## Application rows and preview refinement

The Windows UI screenshot confirmed the cards and preview render locally. The next revision uses owner-drawn native listbox rows with real locally extracted executable icons, application names, window titles and separate state labels. Unknown executable names fall back to their stems and inaccessible icons to the generic system icon. Single-click/keyboard selection replaces the Select button without bypassing fit/restore identity checks. Live preview shows estimated diagonal, computed dimensions, current host resolution, and matching disabled pixel fields. Native inputs remain for accessibility; full custom input styling is deferred. Mac layout keeps the corresponding preview treatment; native window-list feature parity remains future work.

## Inches-first sizing

The primary Windows workspace input is now an editable desired-diagonal combobox with common inch presets and arbitrary positive custom values. Resolution presets remain an alternative sizing mode; width/height inputs are shown only for custom resolution. The desired diagonal is shown as an estimate while pixel modes are active and the previously entered inch value is restored when switching back. Actual computed pixels are still shown in the live preview. The Mac physical-size input uses the same label. Local verification pending.

## Physical display size selection

Both platforms use editable inch dropdowns for physical and desired sizes. The physical list covers common laptop, desktop and TV diagonals, including 41.5 and 42 inches. Typed decimals, saved values and detected/calibrated sizes are retained. The official icon is displayed in the repository README; see `assets/README.md` for the brand specification and exported artwork.

## Brand update

The official icon uses a charcoal-to-near-black diagonal gradient (#34383e → #08090b) beneath the existing four square outlines. Cyan is reserved for the innermost outline. See the [icon specification](../assets/README.md). The application's workspace matte is unchanged.

## Header and mode switches

Use the installed icon in the header on both platforms. Windows matte and virtual maximize are native keyboard-operable buttons with switch-style owner drawing and explicit On/Off accessible labels, synchronized with actual mode state after actions, timers and emergency restoration. Preserve system accent and high-contrast colors. Application selection is rounded; the footer is slightly smaller but still supports two lines of errors. The Mac uses a native NSSwitch for its existing matte preference; unlike Windows, that switch configures the next workspace session. Native input styling and full dark appearance remain deferred.

## Appearance and native inputs

The header includes a System / Light / Dark appearance selector, applied to this app only and saved separately from workspace sizing defaults. Windows uses a shared palette for cards, labels, list rows, buttons and switches, reads the OS app-theme preference for System mode, and falls back to native colors for high contrast. Dark title bar is best-effort through DWM. Native dropdowns and some edit/scrollbar chrome retain Windows system rendering; this is intentionally not an unsupported global dark-mode hook. Native combo selection height and custom numeric edit alignment/margins improve readability. macOS uses NSAppearance with its native controls. Local visual, keyboard and contrast verification is pending.

## Session stability

Active workspace, virtual maximize and matte preview the captured session geometry. Sizing and selection controls lock during those modes or pending fit; Restore and shortcuts remain available. Workspace activation uses the same display as the preview (selected window, otherwise panel). See [Windows acceptance](windows-acceptance.md) for local tests.

## macOS-first UI phase

User deferred multi-monitor enhancements and requested UI work, with next testing on macOS. Match the Windows visual language using native AppKit table rows, app icons and running/hidden/active states, visible Accessibility status, state-aware workspace controls and logical-point preview with separately labeled display-mode pixel estimate. Keep the existing focused-window backend and existing display selector; no new multi-monitor behavior. Fresh Mac installs start with matte off for safer initial evaluation.

## Approved icon internal margin

The owner selected 76% of the rounded tile width for the outer square's centerline. Preserve the gradient, stroke weights, relative square proportions and macOS external padding. See [icon artwork](../assets/README.md). This is app-specific, not a universal Canon rule.

## 0.2.0 macOS focused refinement

Retain the two-column Workspace/Applications layout with reduced spacing, a larger live schematic, selected display and centimetres in the readout, logical points and reported-mode pixels distinguished. One state-aware primary action replaces separate enable/restore buttons; keep floating and menu-bar restoration. Advanced settings contain display selection, appearance, explicit save and help. Scroll the compact panel on smaller displays instead of expanding beyond the available screen. Display version next to the app name. Native menu-bar symbol conveys active/off state, with local Shift-Command-E toggle. Existing activation saves valid preferences. A six-point logical fitting inset and strict three-point containment check gate matte visibility; hide matte during mouse interaction or unverified/unfittable focus. Preserve nominal geometry and bounded retries. No animation, resolution-mode parity, global shortcut or multi-monitor work in this pass. Native validation pending.

## macOS sizing and containment milestone — 0.2.0

Inches remain default; logical resolution permits presets/custom dimensions and non-host-aspect rectangles. Both preserve the other mode's input. Live preview uses rounded logical geometry, physical estimates and separately identified reported pixels, with Rust geometry verification at activation. Invalid geometry disables activation. On app focus change matte hides until the next verified frame; floating Restore is placed only outside the workspace or omitted in favor of menu-bar recovery. Native validation pending.

## Live matte and restore reliability — 0.2.1

Session-only matte control via the existing switch and status menu; explicit off/visible/paused state, without changing workspace geometry or restoring windows. Only require AX mutability for attributes that need changing, and preserve original frames on uncertain AX restore failures. Native verification pending.

## 0.2.2 corrective macOS pass

Use Canon light canvas and preferred charcoal panel surfaces, native appearance and labels, recursive appearance redraw. Live preview reads current field editor and refreshes after combo selection; keeps host schematic visible for invalid size, fills inner region and allows full multiline dimensions. Matte panels use explicit frames without AppKit's ordinary window constraint, actual frame verification before/after ordering and on subsequent samples; fail open on mismatch. Matte-only 12/8-point fit/verification clearance, original 6/3 off. No new platform scope. Native validation pending.
