<img src="assets/focal.svg" alt="Focal icon" width="100" height="100">

# Focal

> A screen within a screen.

Physical workspace management for Windows and macOS.

Focal aims to simulate a smaller physical workspace within a larger display without changing display resolution or resampling the desktop.

## Current status

M1 Windows GUI prototype: select a normal resizable window, preview its target geometry, fit and restore its placement. The CLI remains available separately. The user reports successful local checks of the window dropdown, resizing, matte, emergency matte shortcut and original window restoration. The user also confirmed the revised virtual maximize works locally, but the transition was not very smooth. The user reports the event-driven refinement feels better. Multi-window Workspace Mode is awaiting local testing. Broader compatibility and calibration accuracy remain unverified. Windows is the first native target; a separate experimental macOS AppKit prototype is now present and awaits local Mac testing. These are the only supported platforms; Linux is out of scope. See [AGENTS.md](AGENTS.md) for design and milestones.

## Build and run locally

All compilation, formatting checks, linting and tests run on local Windows or macOS machines only. GitHub stores source and documentation; no GitHub Actions build workflow is used.

Install [Rust](https://rustup.rs/) (stable, 1.85 or newer). On Windows, install Visual Studio Build Tools with the Desktop development with C++ workload; on macOS, install Xcode command line tools using `xcode-select --install`.

Windows (PowerShell):

```powershell
New-Item -ItemType Directory -Force -Path 'C:\Ergasterion'
Set-Location 'C:\Ergasterion'
git clone https://github.com/d-grigoropoulos/focal.git focal
Set-Location 'C:\Ergasterion\focal'
```

macOS (Terminal):

```sh
mkdir -p ~/Ergasterion
cd ~/Ergasterion
git clone https://github.com/d-grigoropoulos/focal.git focal
cd focal
```

For an existing checkout, move the repository directory (including `.git`) rather than cloning over or deleting uncommitted work. Run the following build commands from the checkout root:

```sh
cargo build --locked
cargo test --locked
cargo run --locked --bin focal-cli -- 3840 2160 55 32
cargo build --release --locked
```

Arguments: host width in pixels, host height in pixels, host diagonal in inches, target diagonal in inches.

Expected output:

```text
2234 x 1257 px at (803, 451)
```

Run the GUI on Windows: `.\target\release\focal.exe` (or double-click it in File Explorer).

Run the geometry CLI directly:

- Windows (PowerShell): `.\target\release\focal-cli.exe 3840 2160 55 32`
- macOS: `./target/release/focal-cli 3840 2160 55 32`

### Windows GUI usage

1. Open a normal resizable application, such as Notepad. Restore it from maximized mode first.
2. In Focal, enter the physical monitor diagonal and desired diagonal in inches.
3. Choose the application's window title in the dropdown and click **Select**. Click **Refresh** if a window was opened after Focal started. Check the preview.
4. Click **Fit window**. Click **Restore** to undo; closing Focal attempts restoration. Choose a smaller size if the centered region overlaps the taskbar.

The preview uses the target window's monitor and native desktop pixels. M1 compensates for invisible Win32 borders using the visible DWM frame. This version can optionally hide unused pixels with cinematic matte and refit a selected window after native maximize. It does not force fullscreen windows, change resolution, or manage multiple windows.

The Windows GUI uses windows-sys (the first build may download crates); no administrator privileges or GitHub Actions are needed for normal local use. The dimensions assume uniform pixel density and native aspect ratio.

## Development

```sh
rustup component add rustfmt clippy
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for development guidelines. This is a personal project; no distribution license has been selected.

## Physical calibration and accuracy

Select a target on your monitor first. **Detect EDID size** tries to read the monitor's reported active dimensions. EDID is an estimate, may be rounded or incorrect, and may not be available on mirrored or virtual displays. Enter the size manually if detection fails.

For more accurate calibration:

1. Move Focal onto the same physical monitor as the selected target.
2. Click **Show ruler**. The black bar is intended to be 10 cm, or shorter if it cannot fit in the settings window.
3. Measure the black bar end to end with a physical ruler; enter the actual length in centimetres (e.g. 9.83) and click **Calibrate**.
4. The physical monitor diagonal is recalculated from measured pixels. The calibration is saved locally under `%LOCALAPPDATA%\Inchception\calibration` when the monitor identity is unambiguous. Selecting that monitor at the same resolution loads it again; otherwise re-enter or recalibrate.
5. Click **Preview**, then **Fit window**. The app reports predicted and observed visible-frame dimensions in pixels, centimetres and inches. These are estimates based on the entered or calibrated physical size, not direct physical measurements.

The app now compensates for invisible Win32 borders using DWM extended frame bounds and checks the resulting visible rectangle. Some windows may adjust their bounds, and the result depends on accurate calibration, native mapping and square pixels. Recalibrate after changing display mode, TV overscan, or scaling behavior. The ruler itself is not a traceable measuring instrument; use a real ruler. Manual input remains available.

## One-command Windows update

Close Focal normally, then open PowerShell 7. The first time only, pull the new script:

```powershell
cd C:\Ergasterion\focal
git pull --ff-only
```

For subsequent updates, run:

```powershell
cd C:\Ergasterion\focal
.\update.ps1
```

The script uses its own directory as the checkout root, refuses a dirty working tree or a branch other than main, checks that Focal is closed, pulls using fast-forward only, builds locked release binaries locally, and launches the GUI only after a successful build. It never resets Git or forcibly terminates the application. Use `.\update.ps1 -NoLaunch` to update and build without opening the GUI. If script execution is blocked, review the script and use `pwsh -NoProfile -ExecutionPolicy Bypass -File .\update.ps1` for that invocation only. No permanent execution-policy change is needed.

This is a development convenience script, not an automatic updater or installer. macOS continues to use the documented manual Cargo build commands.

## Windows graphical update launcher

For day-to-day use, launch `target\release\focal-launcher.exe` instead of the main executable. The launcher checks GitHub on startup, asks before applying source updates, fast-forwards a clean main branch, builds locally, and starts Focal only after a successful update build. When up to date, it starts the existing recorded build without recompiling. A failed network check offers to open the existing build offline; declining an available update also opens the existing build if present.

First-time setup (PowerShell 7, with Focal and its launcher closed):

```powershell
cd C:\Ergasterion\focal
git pull --ff-only
.\update.ps1 -NoLaunch
.\target\release\focal-launcher.exe
```

If script execution is blocked, review it and use `pwsh -NoProfile -ExecutionPolicy Bypass -File .\update.ps1 -NoLaunch` for that invocation. Create a desktop shortcut pointing to `C:\Ergasterion\focal\target\release\focal-launcher.exe`; keep the executable inside the checkout.

The launcher is a local development helper, not a background service, installer, or release downloader. It checks GitHub only when opened and uses existing Git/Cargo tools. A small build-commit marker in the ignored target directory records a successful build. It never force-resets the checkout or kills the GUI. Launcher-driven GUI builds use an isolated Cargo target directory and capture diagnostics in a local log; there is no separate build console. The last installed GUI is not replaced on compilation failure. If launcher code itself changes, close both applications and run `.\update.ps1 -NoLaunch` to rebuild the launcher, which cannot replace its own running executable. Native macOS updater support is not implemented.

## Cinematic matte (Windows)

1. Select and fit a normal window to the desired workspace.
2. Click **Enable matte**. Four opaque black strips cover unused monitor pixels, and the Focal control panel minimizes.
3. Press **Ctrl+Alt+M** to remove the matte and reopen the controls, or use **Disable matte** if the control panel is accessible.
4. Click **Restore** to undo the window resize separately.

Matte is opt-in and never starts automatically. Enabling it requires registering the emergency hotkey; if registration fails (another application may use it), no overlays are displayed. The strips are non-activating and click-through, not cursor confinement. The app removes matte on display/settings changes or if the fitted target no longer matches the workspace (checked every 500 ms). Closing Focal removes the strips; Restore removes them as well. If the process terminates, Windows destroys its windows. Other monitors are not intentionally masked. Exclusive fullscreen and other topmost windows can interfere. Matte may obscure the taskbar visually while active; use the emergency shortcut. Long periods of uneven panel use may contribute to uneven OLED wear. No display resolution changes or pixel resampling.

### Window selection

The dropdown lists visible, titled, non-minimized, non-maximized resizable windows on startup and when Refresh is clicked. If a window is missing, restore it down using its title-bar button, then refresh. Select validates the window again before creating a target; no countdown or focus switch is required. Restore any previously fitted window before choosing another. Elevated, hidden and non-resizable windows remain unsupported.

## Virtual maximize (Windows, experimental)

1. Select an ordinary resizable window and click **Fit window**.
2. Click **Enable virtual maximize**. The workspace geometry is fixed for this session.
3. Click the selected application's usual Windows maximize button. Focal detects native maximize, requests a normal window state, then fits it to the saved workspace.
4. **Disable virtual maximize** stops monitoring without changing the current window size. **Restore** disables both workspace modes and restores the original window placement.

This is best-effort, not an operating-system virtual monitor or a replacement for the Windows maximize API. The window may briefly fill the real monitor. The app subscribes to selected-window state and location notifications, coalesces them on its GUI thread, and retains a 250 ms safety timer (30 ms during a pending transition). It falls back to timers if notification registration fails, and stops on a monitor change, target closure, failed restore/refit, or a sustained loop of more than eight restore requests in ten seconds. Repeated deliberate maximize clicks are supported; a short frame-settling interval and one bounded refit retry accommodate delayed Windows frame updates. The status shows the number of confirmed refits or the reason the mode stopped. It leaves ordinary moves and resizes alone. Matte may be removed during native maximize for safety; re-enable matte after the refit. Minimized windows suspend monitoring until restored; unrelated system settings notifications no longer cancel virtual maximize unless the workspace is invalidated. Exclusive fullscreen and custom maximize implementations are not supported. Uses out-of-context WinEvent notifications only; no in-process hooks, injection or drivers. Local native testing is required.

### Local build diagnostics

The launcher builds the GUI into `target/launcher-build` before replacing `target/release/focal.exe`. If Cargo fails, the previous GUI remains untouched and the launcher offers to open `target/focal-build.log` in Notepad. The dialog also includes the end of the compiler output. The log stays on the PC and is overwritten on the next launcher build. The manual `update.ps1` helper still builds all binaries in the standard target directory and shows diagnostics in PowerShell; use it with both GUI and launcher closed to refresh the launcher itself. No hosted builds or log uploads.

## Workspace Mode (Windows, experimental)

Move the Focal controls onto the monitor to manage, enter the physical and desired diagonal, and click **Enable workspace** (restore any single-window fit first). No individual selection is needed. Normal application windows that extend outside the workspace are moved or shrunk only as needed; native maximize is reactively converted to a workspace-sized normal window. Newly opened eligible windows are checked every 250 ms. Windows on other monitors, minimized windows, owned dialogs, topmost/tool windows, hung windows and protected windows are excluded or skipped. Dragging is left alone until released. **Enable matte** optionally masks the unused area; **Ctrl+Alt+M** removes only matte. **Ctrl+Alt+Backspace**, **Disable workspace**, or **Restore** stops confinement and requests original placements for tracked windows. Restoration is asynchronous and best-effort; retry Disable if requests fail. The hotkey must register before enabling. No cursor capture, shell/taskbar replacement, true OS virtual monitor, fullscreen interception or crash-recovery journal. Up to 64 modified windows are tracked; repeated rejected requests are bounded. Use a few ordinary windows for initial testing. No hosted builds or tests.

### Always-visible matte Restore button

When matte is enabled, a small topmost **Restore** button appears near the monitor's right edge, preferably within the black upper margin. It remains visible without hovering, swiping, or invoking a gesture. If the matte is too narrow, it may overlap a small corner of the workspace. Click it to remove matte, stop the active workspace or single-window virtual maximize session, request original window placement(s), and reopen the controls. Ctrl+Alt+M still removes only matte. The button is an independent non-activating tool window; the safety timer reasserts its visibility and topmost position without focus, including after ordinary show-desktop gestures if Windows allows. If the button cannot be created or maintained, matte is not enabled or is removed. Secure desktop, other virtual desktops, and exclusive fullscreen can still hide it; keyboard escape shortcuts remain available on the ordinary desktop. Local verification required.

## Resolution presets and local defaults

The sizing dropdown offers physical inches, common exact pixel dimensions (HD through 5K, including ultrawide), and Custom resolution. Pixel mode centers the requested native-pixel rectangle without changing the Windows display mode or resampling. A preset that cannot fit within the monitor's usable work area is rejected, not silently scaled. Save as PC default stores the physical size and selected sizing mode/dimensions in `%LOCALAPPDATA%/Inchception/defaults.txt`, separately for each Windows user on each PC; nothing is synced or committed. Existing ruler calibration remains available. The visible application list refreshes every 1.5 seconds and shows titled top-level windows, including maximized, minimized and non-resizable windows (the latter are labeled and cannot be fitted). Click a row then Fit window, or double-click/select before Preview. Fitting a maximized/minimized eligible app saves its original placement and requests restore before fitting. Existing single-window restore restrictions remain. Workspace Mode needs no application selection. Local compile and UI testing pending.

## Application icon

The official icon uses three thin white concentric square outlines and a cyan innermost outline on a subtle charcoal-to-black diagonal-gradient tile, with 76% symbol coverage relative to the tile. See [icon artwork and specification](assets/README.md) for the master, colors, optical sizes, platform integration and local build instructions.

- [Editable SVG master](assets/focal.svg)
- [High-resolution PNG](assets/focal.png)
- [Multi-resolution Windows ICO](assets/focal.ico)

Windows: `build.rs` generates the embedded icon locally for the app and launcher. To update the launcher/desktop shortcut icon, close Focal and its launcher and run `git pull --ff-only` followed by `.\\update.ps1 -NoLaunch` in the local checkout. Windows may cache shortcut icons. macOS: `macos/MakeIcon.swift` generates the iconset and the local bundle build uses `iconutil` to create the ICNS. No hosted builds. The Windows icon has been seen in local screenshots; macOS integration remains unverified.

## macOS prototype (42-inch → 32-inch)

Build locally with `bash macos/build.sh`, then `open target/macos/Focal.app`. The native Swift/AppKit adapter uses the existing Rust geometry CLI and macOS Accessibility APIs, with a display picker, 42/32-inch defaults, optional matte, focused-window confinement and a persistent Restore control plus menu-bar fallback. It does not change display resolution or create a virtual monitor. See [macOS setup and acceptance tests](macos/README.md). Local compilation and hardware verification are pending.

## Shared interface direction

Windows and macOS now follow the same Apple-inspired Workspace / Applications layout. Windows is the reference for current functional testing. The Mac app list is informational until single-window fitting is implemented. See [shared interface design](docs/interface.md) for the UI contract and remaining platform differences. Local verification pending.

The Windows interface includes a live graphical workspace preview, rounded settings groups, simplified mode buttons and expandable advanced calibration. See [interface design](docs/interface.md). Local visual and functional testing pending.

Workspace sizing now emphasizes **Desired size (inches)**, with common diagonal choices and editable custom inches. Optional resolution presets and custom pixels remain available via the sizing-mode selector; pixel input fields are hidden unless custom resolution is selected.

Both physical and desired display diagonals are editable inch dropdowns, with custom decimal values supported. The physical display list includes 41.5″, 42″, 55″ and larger TV sizes. Selecting a physical diagonal updates the preview; it does not change Windows or macOS display settings.

The Windows interface now presents the matte and virtual-maximize controls as state-aware switches, with the installed Focal icon in the header. The Mac prototype uses its native matte switch and matching branded header. Local testing pending.

Appearance can be selected in the header: **System**, **Light**, or **Dark**. The preference is saved locally, independently of workspace defaults. Windows native dropdowns may retain the OS appearance; high-contrast settings take precedence. No operating-system theme settings are changed.

## Windows stability testing

Follow the [local Windows acceptance checklist](docs/windows-acceptance.md) before further feature development. The active workspace preview is frozen to the actual session geometry, and sizing/selection controls are locked until the session ends. Workspace uses the selected application's display when a selection exists, otherwise the control panel display. The user reported 14 passes, no failures and 3 untested items on the shorter local checklist on 2026-12-10. See [manual acceptance report](docs/windows-test-results-2026-12-10.md). Exact tested commit and broader test coverage are not established.

### Responsiveness pass

Live preview and matte validation now use lighter monitor geometry queries; the application list pauses cosmetic refresh when minimized, while workspace and emergency restoration remain active. Display and system-settings notifications share the safety validation path. No measured performance claim or new local acceptance result yet; testing is deferred to the next phase.

## Next evaluation: macOS interface

Multi-monitor enhancements and remaining Windows acceptance tests are deferred. The next local evaluation is on macOS, with a revised native application list, visible Accessibility status and clearer workspace preview. See [macOS build and first-use instructions](macos/README.md). Mac compilation and hardware validation remain pending.

## Focal migration

Formerly Inchception. Existing checkouts keep their Git history and remote; use the lowercase `focal` directory under Ergasterion. Quit both old and new applications before rebuilding. The old bundle/executables are not automatically deleted; launch the new Focal artifact and update shortcuts. Bundle identifier and legacy local preference/signing storage remain unchanged for compatibility. The bundle path change may require one-time Accessibility reapproval. No new native validation yet.

## Current source candidate — 0.2.2

macOS-first focused refinements: live physical-size preview, compact scrollable native controls, one Enable/Restore action, advanced display and appearance settings, native menu-bar state, and safer edge containment. Six-point fitting clearance; actual AX frame must retain at least three points of clearance before opaque matte is shown. Matte is temporarily hidden during mouse interaction and if a focused window cannot be verified or fitted. No new multi-monitor behavior. Last verified native build revision is not established; no released 0.2.2 binary or native test result is claimed. See [macOS acceptance](macos/README.md#consolidated-macos-acceptance--022).

## macOS 0.2.2 source candidate

Choose inches or logical resolution presets/custom width × height. Live preview shows physical estimates and reported display-mode pixels separately; the Rust helper verifies exact workspace geometry before activation. Matte pauses for unverified frames and on app switches; the floating Restore button never intentionally overlaps the workspace. Native build and acceptance pending; see [macOS consolidated acceptance](macos/README.md#consolidated-macos-acceptance--022).

The 0.2.1 pre-acceptance correction adds live session-only matte controls, a menu-bar status readout, less restrictive fitting of fixed-size windows, and retention of original placements when AX restoration fails temporarily.

## Local macOS installation

After selecting a persistent signing identity, quit Focal and run `bash macos/build.sh --install` followed by `open /Applications/Focal.app`. Use the Applications copy for normal use and Accessibility approval. The plain build still produces `target/macos/Focal.app`; `bash macos/install.sh` installs an existing signed build. No upload or automatic privilege escalation. See [macOS instructions](macos/README.md#permanent-installed-location--owner-approved). Local validation pending.

User-reported 0.2.1 macOS acceptance: 11 passed, 3 failed (appearance, preview and persistent matte clipping), 3 skipped. Accessibility was working at the installed path before this report; persistence across relaunch/rebuild remains unverified. See [test results](docs/macos-test-results-2026-12-11.md). The 0.2.2 correction verifies actual matte panel frames, increases matte-only window clearance, explicitly applies window appearance and refreshes the preview from live field-editor values. Native retesting pending; no released binary.
