# Focal (formerly Inchception)

## Canon

Before project work, read [Canon AGENTS.md](https://github.com/d-grigoropoulos/canon/blob/main/AGENTS.md) and relevant approved standards. Canon governs shared rules; this file is the single local entry point and project reference. Drafts are not mandatory. Report access failures or conflicts; do not invent standards or silently override existing requirements. Canon version: pending approval and pinning.

**Update AGENTS.md with every change.** Read it before starting work. In the same commit, update the relevant section to record what changed and why, the checks run and their results, and any remaining work. This applies to code, tests, configuration, dependencies, documentation, and changes to requirements or design. Record an unrun check as pending.

> A screen within a screen.

Physical workspace management for Windows and macOS.

**Status:** Native prototypes · **Version:** 0.2.2 source candidate · **Scope:** Personal desktop utility

## 1. Vision

Inchception is a lightweight native desktop utility written in Rust. It lets a user define a physically smaller workspace inside a large monitor by specifying a target diagonal in inches. For example, a 55-inch 4K television can host a centered 32-inch working area, with the remaining screen optionally masked in black.

The initial implementation manages real application windows rather than emulating a display device. It preserves the host display's resolution, scaling and refresh rate; it does not promise that applications will render at a different monitor's pixel density.

## 2. Goals and design principles

- Specify the workspace in physical inches, not just pixels.
- Preserve native rendering without screen capture, image resampling or video streaming.
- Offer a quick, reversible way to resize and position windows.
- Optionally mask unused display areas with black overlays.
- Keep resource usage low: event-driven operation, no continuous rendering when idle, and no unnecessary background polling.
- Keep all settings local; no account, telemetry, network service or commercial features.
- Support Windows and macOS only; implement Windows first and macOS second. Linux is out of scope.
- Prefer simple, documented OS APIs and narrowly scoped unsafe code over drivers or unsupported system modifications.
- Never trap the user: always provide an emergency exit, even with overlays or cursor confinement enabled.

## 3. Non-goals (initial versions)

- A true OS-recognized virtual monitor, GPU driver or display driver.
- Changing the physical monitor's resolution, EDID, HDR settings, refresh rate or system-wide DPI scaling.
- Guaranteeing exclusive fullscreen games, protected/elevated windows or all application popups stay in the virtual region.
- Forcing applications below their minimum window size.
- Multi-monitor desktop virtualization, remote streaming, screen recording or OCR.
- Commercial distribution, licensing infrastructure or automatic updates.

## 4. User experience

1. Open Inchception from its tray/menu-bar icon.
2. Select the physical monitor and verify its diagonal (manual entry is always available).
3. Choose a target diagonal, e.g. 24, 27, 32 or 42 inches, or enter a custom size.
4. Choose aspect ratio and alignment. The initial prototype uses the host aspect ratio and centered placement; other options follow later.
5. Preview the physical dimensions and pixel rectangle.
6. Apply to the selected application window. In workspace mode, optionally mask the area outside the rectangle and keep eligible windows inside it.
7. Use a restore/disable action or global emergency shortcut to return to normal desktop use.

### Proposed modes

| Mode | Behavior | Milestone |
| --- | --- | --- |
| Window fit | Resize and move a selected window into the target region; restore its prior placement. | M1 |
| Matte | Four non-activating black overlays outside the region; selected window remains visible. | M2 |
| Workspace | Best-effort confinement and virtual maximize for eligible windows. | M3 |
| Gaming | Fit compatible borderless/windowed games; no exclusive fullscreen guarantees. | Optional |
| True virtual display | OS-recognized logical display, potentially with a separate mirror/presentation surface. | Research only |

### Minimal interface

A small egui settings window with monitor selector, physical size, target size, preview, Apply, Restore and a masking toggle once supported. Show the effective pixel dimensions, alignment and whether the feature is enabled. Keep the tray/menu-bar icon available when settings close. Provide clear errors instead of silently resizing a different window.

Suggested shortcuts (configurable; register only if available): Ctrl+Alt+I to toggle workspace mode; Ctrl+Alt+Backspace to disable masking/confinement and release the cursor. On macOS, choose platform-appropriate defaults after checking collisions. Include a tray Disable/Restore command and ensure the emergency shortcut works before enabling confinement.

## 5. Physical geometry

### Inputs and coordinate systems

- Host monitor active physical width and height in millimetres, preferably from reliable metadata; allow manual calibration (EDID may be missing, rounded or incorrect).
- Host monitor rectangle in native desktop pixels, including signed origin for multi-monitor layouts.
- Host aspect ratio and target aspect ratio, with positive finite dimensions.
- Target diagonal in inches; 1 inch = 25.4 mm.
- OS coordinate transforms and scale factor. Windows DPI-aware screen coordinates and macOS logical points must not be mixed with backing pixels.

For target diagonal `D` and aspect ratio `a:b`:

```text
width_mm  = D * 25.4 * a / sqrt(a*a + b*b)
height_mm = D * 25.4 * b / sqrt(a*a + b*b)
width_px  = round(width_mm  * host_width_px  / host_width_mm)
height_px = round(height_mm * host_height_px / host_height_mm)
x = host_x + floor((host_width_px  - width_px)  / 2)
y = host_y + floor((host_height_px - height_px) / 2)
```

When target and host share aspect ratio and the host pixels are square, the shortcut is `target_px = round(host_px * target_diagonal / host_diagonal)` independently for each axis. Reject out-of-range or physically impossible configurations instead of silently distorting them. Convert the final region into platform coordinates; account for native window borders, taskbar/Dock and actual available work area according to mode. If the region overlaps a reserved work area, show a warning or offer an explicit fit-to-work-area alternative (which may change the realized diagonal).

### Reference case: 55-inch 4K, 16:9 → 32-inch 16:9

| Property | Host | Workspace |
| --- | --- | --- |
| Diagonal | 55 in | 32 in |
| Dimensions | 3840 × 2160 px | 2234 × 1257 px |
| Physical width | ~121.8 cm | ~70.8 cm |
| Physical height | ~68.5 cm | ~39.8 cm |
| Pixel density | ~80.1 PPI | same |
| Area occupied | 100% | ~33.85% |

Centered desktop-pixel rectangle on a monitor at (0,0): `(803,451,2234,1257)` as `(x,y,width,height)`. Odd-pixel remainders go to the right/bottom. Geometry uses the actual active display area rather than nominal marketed dimensions wherever available.

The workspace is **not** a 32-inch 4K monitor: it uses the host panel's native pixels. Achieving higher pixel density physically would require a different panel. Display scaling remains unchanged.

## 6. Architecture

```text
               UI (egui / eframe)
                 Tray / Hotkeys
                        |
                Application state
                        |
       +----------------+----------------+
       | Shared core: geometry, config,  |
       | window policy, session state    |
       +----------------+----------------+
                        |
                 Platform traits
                 /              \
        Windows / Win32     macOS / AppKit + AX
          windows crate       objc2 bindings
```

Keep pure computations independent of any OS or UI. Represent platform window and monitor identities with opaque handles; never assume that handles remain valid after window destruction or display changes. Normalize coordinates into a shared model and convert at platform boundaries. Let the platform adapters own resources, subscriptions, overlays and permission checks. Event-driven window notifications are preferred, with bounded reconciliation only when required. Debounce/coalesce events and suppress feedback from the app's own window updates. UI and platform APIs must respect their required thread affinity.

### Suggested repository layout

```text
inchception/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── AGENTS.md
├── .gitignore
├── src/
│   ├── main.rs
│   ├── app.rs
│   ├── core/
│   │   ├── mod.rs
│   │   ├── geometry.rs
│   │   ├── config.rs
│   │   └── session.rs
│   ├── platform/
│   │   ├── mod.rs
│   │   ├── windows.rs
│   │   └── macos.rs
│   ├── ui.rs
│   ├── overlay.rs
│   ├── hotkeys.rs
│   └── tray.rs
└── tests/
    └── geometry.rs
```

Start with only the files needed for M1; add modules as they acquire responsibilities. A single binary crate is sufficient initially. Split into workspace crates only when justified. Use conditional compilation and target-specific dependencies. Keep Cargo.lock committed for reproducible application builds.

### Candidate dependencies

| Purpose | Proposed crate |
| --- | --- |
| GUI | `egui`, `eframe` |
| Windows API bindings | `windows` (windows-rs) |
| macOS native bindings | `objc2`, relevant framework bindings; Accessibility FFI as required |
| Tray/menu bar | `tray-icon` |
| Global shortcuts | `global-hotkey` or native registration |
| Configuration | `serde`, `toml`, `directories` |
| Error handling / logging | `thiserror`, `tracing` (only as needed) |

Dependencies are candidates, not locked commitments. Check compatibility, licenses, and supported APIs before adding them. Use stable Rust; choose minimum supported Rust version after dependency selection. Prefer native API calls over introducing libraries for trivial operations.

## 7. Platform design

### Windows (first target: Windows 11)

- Declare per-monitor DPI awareness (prefer Per-Monitor V2) before creating windows.
- Enumerate monitors and obtain monitor/work-area bounds with Win32 APIs. Use display metadata where reliable, manual dimensions otherwise.
- Identify the user's intended target window before the settings UI takes focus, or provide an explicit picker. Exclude Inchception's own windows, shell windows, minimized/cloaked windows and windows that cannot be safely managed.
- Query placement and extended frame bounds (`GetWindowPlacement`, `GetWindowRect`, `DwmGetWindowAttribute`) as appropriate. Restore via saved placement; account for invisible resize borders, non-client metrics and maximized state.
- Apply geometry with `SetWindowPos`; check errors and re-read actual bounds, since the target may refuse or adjust the requested size.
- Use `SetWinEventHook` or suitable native notifications for later workspace management. External maximize/confinement is best-effort; do not inject code into other processes.
- Build matte with up to four borderless, non-activating, taskbar-hidden overlay windows. Handle Z-order, display changes and gaps/overlaps carefully. Masking alone does not restrict window movement or mouse input.
- Optional cursor confinement may use `ClipCursor` only while explicitly enabled, with guaranteed release on normal exit and a recovery path for abnormal termination.
- Respect privilege boundaries; do not automatically elevate to control protected windows.

### macOS (later milestone)

- Use AppKit/Core Graphics for display geometry and scale conversion; require manual calibration when metadata is unreliable.
- Use Accessibility APIs (`AXUIElement`) to query and move/resize eligible windows after user-granted permission. Detect permission denial and degrade gracefully.
- Implement masking using native overlay windows. Test Spaces, menu bar, Dock, fullscreen transitions, Retina scaling and display changes.
- Native fullscreen and maximize/zoom behavior cannot be assumed to match Windows. Document limitations; avoid private APIs in the baseline.

Reference starting points: [Microsoft Win32 window management](https://learn.microsoft.com/en-us/windows/win32/winmsg/windows), [windows-rs](https://github.com/microsoft/windows-rs), [Apple AXUIElement](https://developer.apple.com/documentation/applicationservices/axuielement), [objc2](https://github.com/madsmtm/objc2).

## 8. State, settings and recovery

Use explicit states: Disabled → Applying → Active → Restoring → Disabled, with an error path that tears down overlays, releases the cursor and reports any incomplete restoration. Repeated Apply/Restore actions must be safe and idempotent where possible. Record original window placements once per active session, before changing them. Do not overwrite originals when reacting to subsequent user or system changes. Validate identity before restoring; if a window closed, skip it. Handle partial failures and display disconnects by disabling the session and restoring only where safe. Never restore unrelated windows by reusing stale handles.

Example proposed TOML (schema not final):

```toml
schema_version = 1

[display]
physical_diagonal_inches = 55.0

[workspace]
target_diagonal_inches = 32.0
aspect_ratio = "native"
alignment = "center"
mask_unused_area = false
confine_cursor = false

[behavior]
restore_on_exit = true
start_enabled = false
```

Store settings in the OS-standard per-user configuration directory. Validate values and fall back safely on corrupt settings. Persist configuration atomically. Do not enable masking or confinement automatically on startup in early versions. For later crash recovery, consider a local session journal with identity validation and an optional independent watchdog before enabling persistent cursor confinement; do not claim perfect recovery after a forced process kill. On restart offer an explicit recovery action only for validated windows. Matte windows should disappear when their owning process exits.

## 9. Development milestones and acceptance criteria

### M0 — Repository and design
- [ ] Create GitHub repository, Rust .gitignore and README.
- [ ] Commit this project specification.
- [ ] Initialize stable Rust binary project and local checks.

### M1 — Window fit (first usable prototype)
- [ ] Implement pure geometry and unit tests.
- [ ] Detect/select Windows display; enter physical diagonal manually.
- [ ] Choose target size and preview region in a small GUI.
- [ ] Select an eligible window, save its original placement, fit and restore it.
- [ ] Validate actual resized bounds and report failures.

Acceptance: on a 55-inch 3840×2160 display at supported scale settings, target geometry computes to 2234×1257 pixels for 32 inches. A normal resizable test window fits within the region to within two pixels where OS constraints permit; restoring returns it to its original placement/state. No display resolution changes or overlays required.

### M2 — Matte and controls
- [ ] Add four black overlays outside the region and remove them cleanly.
- [ ] Add tray controls, global emergency shortcut and persistent settings.
- [ ] Test display disconnect, sleep/wake, exit, shortcut conflicts and overlay cleanup.

Acceptance: matte covers only the outside region, does not take focus, and can always be disabled via verified controls. Exit removes all overlays and attempts safe restoration. Masking is visual only, not a security boundary.

### M3 — Best-effort workspace
- [ ] Add eligible-window policy and event-driven resize/confinement.
- [ ] Add virtual maximize, alignment and aspect-ratio controls.
- [ ] Support multiple physical monitors and profiles.
- [ ] Evaluate optional cursor confinement with emergency recovery.

Acceptance: eligible ordinary windows remain within the region when policy is enabled; incompatible windows are ignored or reported without resize loops. No claim that every OS surface or fullscreen application is confined.

### M4 — macOS adapter
- [ ] Implement permission flow, monitor selection, coordinate conversion and native window fit/restore.
- [ ] Port matte, controls and tested workspace features where supported.
- [ ] Document platform-specific differences.

### M5 — Optional experiments
- [ ] Evaluate windowed/borderless gaming compatibility, HDR and overlay behavior.
- [ ] Measure idle CPU/memory and investigate optimizations.
- [ ] Research actual virtual display integration only if window management proves inadequate.

## 10. Testing and quality gates

- Unit tests: reference geometry, target equal to host, invalid inputs (zero, negative, NaN/infinity), different aspect ratios, oversize requests, odd-pixel rounding, negative origins, scaling and partition of overlay rectangles without gaps or overlaps.
- State tests: repeated Apply/Restore, partial failures, closed/replaced windows, changed monitors and stale events.
- Manual native tests: 100/125/150/200% Windows scaling, normal/maximized windows, minimum-size constraints, multiple monitors, protected/elevated targets, taskbar, restart/exit, fullscreen, sleep/wake. Later: macOS Retina/non-Retina, Accessibility denied/revoked, Spaces and Dock.
- Local verification only: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo build --release --locked` on Windows and macOS. No GitHub Actions or hosted builds. Native macOS integration is a later milestone.
- Native window behavior must be tested on a real host; compile/test success does not establish overlay behavior or fullscreen compatibility.
- Performance targets (to measure, not established results): near-zero idle CPU, no continuous capture/render loop, responsive controls, and minimal dependencies. Choose memory/latency budgets after the prototype is measured.

## 11. Risks and open decisions

| Risk / question | Proposed handling |
| --- | --- |
| Incorrect monitor physical size | Manual override and ruler-based calibration |
| DPI or Retina coordinate mismatch | Explicit coordinate conversions and native testing |
| Some windows reject resize | Check applied geometry and report/skip |
| OS maximize and fullscreen bypass | Best-effort handling; document unsupported cases |
| Overlay obscures system controls | Non-activating matte, emergency shortcut, safe defaults |
| Crash while cursor confined | Defer feature until a tested recovery path exists |
| Black bars on OLED displays | Optionally mask; acknowledge prolonged uneven panel usage can cause differential wear |
| Native scaling vs desired resolution | Preserve native pixel density; no resampling in baseline |
| License and distribution | Personal project in a public repository; decide license before offering open-source distribution. |
| macOS minimum version | Decide when adapter development begins |

## 12. Definition of done for the first release

A local Windows executable that lets the user select a display, enter physical and target sizes, preview and fit an ordinary window, restore it reliably, and optionally enable a removable black matte once M2 is complete. It builds from source using documented commands, passes local build and geometry tests, and has been manually verified on the intended Windows machine. No driver installation or online service required.

## 13. Development conventions

- Keep `AGENTS.md` updated when scope or architecture changes; use README for quick-start and usage.
- Implement in small commits with tests for new pure logic.
- Do not claim features are implemented until tested; record platform limitations explicitly.
- Keep unsafe code isolated with safety comments and ownership/lifetime invariants.
- Never add telemetry, network calls, admin privileges or display drivers without explicit design approval.
- Prefer a working, reversible M1 before adding overlays, tray integration or workspace automation.

## 14. Local development and builds

All builds and verification are local-only. GitHub is used for source control and documentation, not compilation, hosted testing or distribution of binaries.

- Install stable Rust using [rustup](https://rustup.rs/). The initial crate uses Rust 2024 edition (minimum Rust 1.85).
- On Windows, install the Visual Studio Build Tools with Desktop development with C++ (MSVC and Windows SDK). On macOS, install the Xcode command line tools with `xcode-select --install`.
- Build locally on Windows or macOS. Linux is not a supported target. The standard Windows checkout location is `C:\Ergasterion\focal`; on macOS, use `~/Ergasterion/focal`.
- Keep Cargo.lock committed; use `--locked` for repeatable builds. The Windows prototype uses windows-sys and windows-link; an initial build may require a crate download. Do not require a network service at runtime.
- No administrator rights, custom drivers, installer or GitHub Actions are needed to run the initial executable.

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
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --bin inchception-cli -- 3840 2160 55 32
cargo build --release --locked
```

The example prints a centered 2234 × 1257 pixel region at (803, 451). The separate CLI remains a geometry calculator. The Windows GUI launches without arguments.

Run the Windows GUI directly with `.\target\release\inchception.exe` and the CLI with `.\target\release\inchception-cli.exe 3840 2160 55 32`. On macOS use `./target/release/inchception-cli 3840 2160 55 32` until the native adapter exists. Test window placement on a real Windows host.

## 15. M1 Windows prototype implementation note

Use native Win32 controls through windows-sys for the first GUI rather than introducing egui immediately. The GUI is a Windows subsystem executable; inchception-cli preserves the geometry utility on both platforms. This reduces initial dependency count; the shared GUI framework remains an open decision for the macOS milestone. Select a target using an explicit three-second timer, preview the geometry, apply, and restore. Only normal visible, titled, resizable windows are eligible. Original WINDOWPLACEMENT is saved once before fitting; a per-window property and process/thread identity help reject recycled handles. On normal close attempt restoration. The initial prototype refuses regions overlapping the work area boundary. Visible frame correction is added in section 16; DPI layout on monitor transitions, hung-window handling and manual Windows verification are follow-up tasks. No matte, cursor confinement or virtual maximize yet.

## 16. Physical measurement and calibration

- Use an active monitor device-interface identity, read its EDID via SetupAPI/registry read-only when available; reject invalid base block checksums and missing dimensions. EDID is explicitly an estimate, not guaranteed true size.
- Offer an explicit ruler calibration on the same display as the target. Draw a native-pixel horizontal bar up to approximately 10 cm, constrained by available UI width; measure its actual pixel extent and require a physical ruler measurement in centimetres. Reject stale monitor identity, mode or bar geometry.
- Infer the host diagonal from the measured horizontal span and the display pixel diagonal, assuming square pixels and a uniformly mapped native mode. Store calibrated diagonal locally per monitor interface and resolution when identity is unambiguous. Do not silently use one monitor's calibration for another. Manual input remains editable.
- Use DWM extended visible frame bounds to compute invisible border insets, expand the requested Win32 outer rectangle, and read the resulting visible frame to report actual pixel extent and estimated physical dimensions. Reject unavailable or unusual bounds rather than silently claiming precision.
- A post-fit readout is not an independent physical measurement. Verify with a physical ruler; mirrored displays, display mode changes, non-native scaling, overscan and application constraints can affect accuracy.
- Native Windows validation, graphical monitor thumbnail, DPI layout on monitor transitions and macOS calibration integration remain follow-up tasks.

## 17. Local Windows update workflow

The Windows checkout at `C:\Ergasterion\focal` includes `update.ps1`, a manually invoked PowerShell 7 development helper. Close the GUI normally before updating. The helper uses a clean main branch, fast-forward-only Git pull, a locked local release build of both binaries and launches only on build success. It must not reset or discard local changes, kill the running application, elevate privileges, change system execution policy or run in the background. Provide a NoLaunch switch. The build and verification remain exclusively local. macOS uses the manual build workflow until a native helper is needed. See README for first-time bootstrap and usage.

## 18. Startup update check (Windows development launcher)

User-approved exception to the local-only baseline: an independently launched Windows update helper may contact the configured GitHub origin via Git on startup. It checks the clean main checkout, compares remote and local commits, and requests consent before fast-forwarding and compiling. The main Inchception GUI remains offline and no telemetry, background polling, accounts or automatic installation are added. Use a last-successful-build commit marker under the ignored target directory to avoid rebuilding unchanged code. Preserve local changes and allow explicit offline launch of an existing binary. Build the GUI and CLI only during launcher-driven updates to avoid overwriting the running launcher. The manual update.ps1 helper refreshes all executables when closed. No macOS updater yet. See README for local setup and desktop shortcut instructions.

## 19. M2 cinematic matte prototype

Use four non-overlapping native Win32 layered black popup strips around the existing fitted workspace. Only nonempty strips are created, with negative monitor origins and odd pixel remainders handled by the pure geometry module. The windows are click-through, topmost and non-activating, with no taskbar entries, and are destroyed when matte is disabled or the app closes. Do not enable until Ctrl+Alt+M is registered successfully and the visible target frame matches the selected region. Minimize the control panel on enable; hotkey or explicit off restores it without changing the target placement. Restore and close remove matte before attempting window restoration. Remove matte on display or system settings changes and on target/geometry mismatch via a one-second GUI timer active only while matte is enabled. No cursor hooks, confinement, virtual maximize or monitor-resolution changes. Native tests must cover hotkey conflicts, display changes, closing, multi-monitor edges, focus and Z-order. Matte remains off by default; note OLED uneven wear and exclusive fullscreen limitations.

## 20. Direct target selection

Replace the three-second foreground capture with an explicit dropdown of visible, titled, non-cloaked normal resizable top-level windows, populated at startup and on Refresh. Show titles and process IDs for disambiguation; revalidate process/thread identity, title and eligibility before attaching a target marker. The selected window remains explicit and no focus switch or timed interaction is needed. Restore the existing fitted window before changing targets. Maximized/minimized or elevated windows are not supported by this prototype; restore down before selection. No automatic enumeration loop is needed.

## 21. Local-only builds and verification

User decision: no hosted build or CI runs. Remove the GitHub Actions workflow. Keep source, tests, Cargo.lock and documentation in GitHub; compile and verify on the user's Windows or macOS machine. The Windows launcher and update.ps1 continue to pull source and compile locally. Report unverified changes explicitly; do not claim that a commit has been compiled or tested until local evidence is available.

## 22. M3 single-window virtual maximize prototype

Opt-in after a successful Fit, freeze the selected target's monitor, workspace and estimated PPI. Poll only that validated target at 250 ms while enabled. On native maximize, request SW_RESTORE asynchronously, then on a subsequent timer tick refit using the original saved placement (never overwrite it). Bound the pending restore to three seconds, reject rapid repeated maximize attempts, stop on display changes, target loss, or failed refit. Keep ordinary moves and resizes unrestricted. Matte is removed if native maximize invalidates its geometry; it can be re-enabled manually. Disable virtual maximize stops the timer; Restore and close stop both modes before restoration. This is reactive and can visibly flash native maximize, not a true OS-level virtual maximize, and does not address custom fullscreen or other windows. Local compile, lint, geometry and native tests only; no hosted verification. General confinement and event-driven multi-window handling remain later milestones.

## 23. Local build failure recovery

Give the window picker enumeration vector an explicit Vec<WindowChoice> type: the EnumWindows LPARAM cast erases the type relationship to the callback, producing E0282 without an annotation. The Windows launcher captures local Cargo stdout/stderr in target/inchception-build.log and offers to open it after a failed build. Compile the GUI alone into target/launcher-build, then copy to a sibling temporary file and rename over the installed GUI only after success, source identity checks and a closed-process check. Keep launcher and CLI refresh in the manual script; refuse manual builds while the launcher is running. Local verification remains required. No hosted CI or uploads of logs or binaries.

## 24. Local verification baseline

For the implementation through commit `be444d2`, the user reported passing local Windows checks for window dropdown selection, resizing, black matte, emergency keyboard shortcut and original window restoration. The initial checklist also marked virtual maximize as passed, but the user subsequently asked what it meant; treat that test as unconfirmed until explicitly retested. These are user-reported smoke tests, not evidence of full platform compatibility, calibration accuracy, or successful execution of every Cargo quality check. All verification remains local-only.

## 25. Virtual maximize reliability correction

User reported that virtual maximize worked initially but later failed. Review identified plausible causes, not a confirmed diagnosis: the original two-second repeat guard disabled the session after a second maximize, and immediate frame validation could reject a still-settling DWM frame. Replace this with explicit Ready/Restoring/Settling phases, later frame confirmation, one bounded refit retry, and a rolling cap of eight restore requests per ten seconds. Suspend on minimize; check actual monitor/work-area geometry on settings changes rather than canceling on unrelated notifications. Keep a visible confirmed-refit counter and persistent stopped reason. The five earlier smoke tests remain user-reported; virtual maximize is intermittent and requires repeat local testing. No hosted builds or tests.

## 26. Event-driven virtual maximize refinement

The user confirmed the reliability revision at `7fbcfa3` worked locally, but the transition was not very smooth. Add process/thread-scoped out-of-context WinEvent notifications for the selected window's state and location changes. Filter the exact HWND and top-level object, coalesce notifications into a private GUI message, and handle all mutations on the GUI thread. Unsubscribe automatically when virtual maximize is disabled, restored, or closed. Keep the 250 ms safety timer and use a 30 ms transition timer only during pending restore/refit/settling; fall back to timer-only if registration fails. Show the notification/fallback mode in the status. Preserve existing timeout, retry, loop guard and placement restoration. This is still reactive, not interception of the native maximize operation; native animation may remain visible. No injected code, drivers, global keyboard hooks or hosted builds. Local verification of the new code and visual smoothness is pending.

## 27. Automatic multi-window Workspace Mode prototype

The user reported improved smoothness after the event-driven single-window change. Add an explicitly enabled, separate workspace mode on the display containing the control panel. Freeze the centered geometry; refuse overlaps with reserved work area. No target selection required. On a 250 ms local GUI timer enumerate eligible visible, titled, non-owned resizable windows on that monitor; skip own windows, shell, tool/topmost windows, hung windows, minimized or cloaked windows, and move/size loops. Save validated identity and original placement before changing a window; clamp ordinary visible rectangles with pure geometry, shrink only if larger than workspace, convert native maximize to normal workspace fit. Use asynchronous position/restore requests and bounded retries. Limit to 64 modified windows, leave other displays alone, stop on invalid display geometry. Require Ctrl+Alt+Backspace registration before changes; stop timer and remove optional independent matte before requesting original placements. Keep rejected restoration requests for manual retry. Asynchronous acceptance is not proof of restoration, and forced termination can lose original placements. Single-window modes remain available separately. Local tests required; no cloud compilation or testing. Event-driven multi-window reconciliation, explicit monitor picker, virtual taskbar and crash recovery remain future work.

## 28. Persistent matte restore affordance

User requested a small Restore button visible in matte without gestures. Use a separate unowned, topmost, non-activating tool popup containing a native Restore button, positioned preferentially in the upper-right matte margin with bottom/right alternatives and a small workspace-corner fallback for thin matte. Preserve the click-through black strips. Do not parent or own the popup by the minimized controls, auto-hide, or depend on hover/gestures. Post a private GUI message from the button and validate the sender against the active matte instance before routing through existing full Restore semantics. Destroy the popup with matte. Reassert visibility and topmost position on the 500 ms matte safety timer without activation; fail open if the button cannot be created or maintained. Retain the existing emergency keyboard shortcuts. Secure desktop, other virtual desktops and exclusive fullscreen remain OS limitations. Local compilation and manual gesture/restore tests only.

## 29. Resolution presets, PC defaults and visible app list

Add exact centered native-pixel geometry with tests, common presets plus custom positive width/height and retain physical diagonal mode. Both single-window and workspace sizing use the same validated geometry and work-area check. Persist selected sizing and physical diagonal locally per Windows user/machine; do not activate modes on launch. Replace hidden app combo with visible list, auto-refresh with HWND/PID/thread selection preservation, labels for minimized/maximized/non-resizable windows, manual refresh and double-click selection. Fit restores eligible minimized/maximized targets asynchronously after capturing original placement and uses a bounded timer. Keep actual monitor mode unchanged. No cloud builds; manual local verification required.

## 30. Application icon

Nested-screen identity: dark navy matte, pale outer display outline, cyan inner workspace. Keep a vector reference in assets and generate antialiased 16–256 px Windows icon resources with dependency-free build.rs for the existing MSVC toolchain. Embed into GUI and launcher using binary-specific linker arguments and load resource ID 1 in the main window class. Manual local update is required to rebuild the running launcher's executable. No hosted builds or binary uploads. Other targets retain their existing behavior. Local verification pending.

## 31. Final icon design

User selected the matte-black variant: rounded near-black tile (#08090b), thin white (#eeeeee) concentric square outlines, cyan (#00dce9) innermost outline, black inner screen, 82% symbol width. Replace the former monitor-and-stand artwork in both the SVG reference and the local resource generator. Optically reinforce the lines for smaller icon sizes and simplify to three outlines at 16–20 px. Retain the existing GUI and launcher resource IDs and local-only compilation. No new dependencies. Local Windows visual verification pending.

## 32. macOS 42-inch to 32-inch prototype

User requested a prototype for a future Mac connected to a 42-inch panel. Default host and target diagonals 42/32, selected external display, same aspect ratio. Reuse Rust geometry CLI in a local AppKit application bundle. Native Swift adapter handles AX focused standard resizable windows using point coordinates and explicit AppKit-to-AX conversion, skips full-screen/minimized windows and mouse drags, bounds retries and retains original frames for normal restore. Restrict changes to the selected display. Optional click-through matte and independent floating Restore button plus menu-bar fallback. Stop on Space/display changes; do not activate at launch. Local preferences, locally generated .icns, local Swift/Rust build script and ad-hoc signing. No drivers, screen recording, virtual display or OS resolution changes. This is intentionally focused-window confinement rather than full desktop management; macOS compile and hardware acceptance pending. All builds local only.

## 33. Windows interface refinement, first pass

Local screenshot confirms the settings GUI launched after the E0716 correction and the new icon is visible in the title bar. First visual pass: use Segoe UI at a DPI-scaled size with stock-font fallback, draw static labels on the native window background, remove PIDs from displayed window titles while retaining internal identity checks, and show non-open state after the title. Do not change window-management logic or remove controls in this pass. Native compilation and visual acceptance remain local and pending for these changes. Grouping, state-aware buttons and graphical preview remain follow-up work.

## 34. Shared Apple-inspired interface direction

User prefers Apple aesthetics and wants a unified interface across Windows/macOS. Adopt the shared design contract in `docs/interface.md`: common heading, Workspace left, Applications right, advanced display settings, status. Windows first pass rearranges existing controls and consolidates paired workspace/matte/virtual-maximize buttons into state-aware actions with authoritative-state label refresh. macOS adopts the same hierarchy and adds a read-only live app list and explicit save-default action; feature parity remains pending. Preserve native accessibility, system fonts and platform window-management adapters. No shared rendering dependency or hosted builds. Both UI changes need local visual and functional testing.

## 35. Apple-inspired visual implementation

Replace bare Windows control layout with grouped cards, rounded owner-drawn buttons, dynamic geometry preview and a collapsible calibration section. Native inputs, keyboard focus, emergency restore paths and window-management adapters are retained. The macOS interface follows the same composition. System colors and native text remain the default rather than an independent forced dark theme. Windows testing comes first; no compilation, lint or test run outside local machines.

## 36. Windows UI refinement — app rows and preview

User confirmed the redesigned Windows interface launches and renders by screenshot. Refine the application list with two-line native owner-drawn rows and local executable icons, retaining meaningful listbox strings, stable identity, scroll position and keyboard focus. Query only limited process information; do not use presentation metadata for window authorization. Extract icons only when a window list changes and reuse per-process resources; release owned icons with DestroyIcon. Remove separate Select button, use selection change and existing fit revalidation. Show estimated physical diagonal and current display resolution; reflect the computed pixel dimensions in disabled fields for inches mode, preserving last custom dimensions when switching modes. Keep calibration and restore workflows. Local build and functional verification of this revision pending.

## 37. Inches-first desired size

User requested desired size in inches, not pixels. Make the physical and desired diagonals the first two fields; provide common inch presets in an editable native combobox. Keep previously requested resolution presets and custom pixel mode as optional alternatives. Show pixel edit controls only in custom mode, retain last inch and custom values while switching, and continue displaying calculated pixels in preview. Preserve local saved sizing defaults and native geometry. Align macOS label; local compilation and UI verification pending.

## 38. Physical diagonal presets and official icon package

User requested a dropdown for physical size in addition to desired size and complete icon information on GitHub. Both Windows and macOS now expose editable physical/desired diagonal combos, preserving custom and locally saved values. Windows preview handles both edit and selection changes; calibration/EDID still writes the numeric physical size. Mac uses native NSComboBox controls. Document selected matte-black icon, SVG master, optical sizes and local platform-specific generation in assets/README.md, show icon in README and retain no-hosted-build policy. Current changes await local compilation and validation.

## 39. Approved charcoal-gradient icon

User approved a neutral charcoal-to-black diagonal gradient instead of a teal background glow. Preserve the existing square geometry, 82% symbol width, white outer outlines, cyan inner outline and optical sizes. Recreate the approved design as clean vector artwork with sRGB #34383e to #08090b from top-left to bottom-right. Update the SVG, PNG, ICO, Rust resource generator, Swift icon generator and brand documentation. All application builds remain local; native integration of this revision is pending.

## 40. Interface polish following icon approval

Add the current embedded icon to the Windows header and application bundle icon to the Mac header. Draw matte and virtual-maximize actions as state-aware switch rows on Windows while keeping native buttons, focus indicators, visible On/Off labels, and existing restoration and hotkey behavior. Round application selection using system highlight colors. Compact the status footer without losing multiline error feedback. Mac matte uses the native NSSwitch; its existing preference semantics remain unchanged. No backend changes, hosted builds, or full dark mode in this pass. Local verification pending.

## 41. Application appearance and input refinements

Continue user-requested Apple-inspired polish with a locally persisted System/Light/Dark selector on both platforms. Windows shares an application-only palette for custom drawing and text labels, uses the current user's AppsUseLightTheme registry setting for System mode, respects high contrast through SPI_GETHIGHCONTRAST, and requests a matching DWM caption when supported. Native dropdown/scrollbar chrome is retained to avoid unstable theming APIs. Increase native combo selection heights and pad/right-align custom pixel edits. Mac uses native NSAppearance. No window-management changes or hosted builds. Local compilation and visual acceptance pending.

## 42. Windows stability pass

Source review identified live sizing edits while sessions run, and a mismatch between the selected-window preview display and workspace activation display. Freeze preview to active workspace/virtual/matte region, lock geometry and selection controls during active or pending-fit sessions, align workspace activation with preview display, clear stale closed selections and clarify restore-retry labels. Add QHD 55/32 and 4K/logical 42/32 geometry regression cases and a local acceptance checklist. No hosted compilation or tests; these changes require local verification.

## 43. User-reported Windows manual acceptance — 2026-12-10

The user submitted 14 passes, zero reported failures and three untested items on the 17-item in-chat checklist. All six interface items passed; individual normal/maximized/minimized fit/restore and virtual maximize passed; black matte, floating Restore, Ctrl+Alt+M and restore on exit passed. Multiple-window workspace, confinement after dragging and Ctrl+Alt+Backspace remain untested. See `docs/windows-test-results-2026-12-10.md` for the exact report and next steps. Tested executable commit and hardware not supplied. No claim of full acceptance or Cargo test success. Documentation only; no application source change.

## 44. Windows responsiveness pass — acceptance deferred

User requested continued development with remaining manual tests deferred to the next phase. Separate lightweight monitor geometry reads from full monitor identity/EDID calibration queries; use lightweight reads for live preview and matte watchdog. Remove duplicate post-dispatch preview refreshes, keep explicit updates in event handlers, skip cosmetic list refresh when minimized, avoid unchanged workspace status writes, and cache title sort keys. Consolidate duplicate WM_SETTINGCHANGE arms so theme updates and display/work-area safety checks both execute; cancel pending fit on display changes while retaining Restore. Matte remains enabled after unrelated settings changes only if its geometry still validates. Avoid redundant drag checks for already tracked workspace windows. No timers governing confinement or safety removed. No hosted builds or benchmarks; local acceptance remains deferred, including the three previously untested workspace cases.

## 45. macOS UI priority

User explicitly deferred multi-monitor work, requested UI focus, and designated macOS for the next testing phase. Refine the AppKit panel with native icon-based table rows, application states, preserved selection, visible Accessibility status, state-aware workspace/restore and settings controls, larger panel and clearer logical-point versus display-mode pixel readout. Preserve existing focused-window semantics and user preference persistence; new installations default matte off. Do not claim manual fitting or Windows feature parity on Mac. Local-only compilation and testing remain pending. Windows application sources unchanged.

## 46. First local macOS build feedback

User's MacBook Air successfully compiled the Rust release helper and main Swift application (one AXUIElement cast warning). The icon generator failed because NSBitmapImageRep requires isPlanar. Specify false for the interleaved RGBA bitmap and parenthesize the type-ID-guarded AXUIElement cast. Bundle generation did not finish in the reported build. Retry locally; no hosted builds or verified successful bundle yet.

## General guidance — Canon

Read [Canon AGENTS.md](https://github.com/d-grigoropoulos/canon/blob/main/AGENTS.md) for shared ecosystem guidance before project work. This application-specific AGENTS.md records local goals, architecture, decisions, progress, verification and handoff; reference shared rules rather than duplicating them. Respect approved pinned standards, distinguish drafts, and report conflicts or access failures.

## 47. Canon macOS signing implementation

Owner approved persistent signing direction in Canon commit fc8820157992fc1a7dc826577a6a5e6a59075877. Reference [Canon local signing](https://github.com/d-grigoropoulos/canon/blob/main/engineering/macos-signing.md). Local Mac user reported successful bundle creation, then repeated Accessibility prompt despite enabled setting. Introduce explicit fingerprint selection via macos/setup-signing.sh, stored outside Git, stable bundle ID/path, valid identity checks, sign nested helper then bundle, verify signature and compare designated requirements. Require chosen identity or explicit temporary --adhoc. No automatic certificate creation/trust changes or privacy database modifications. Permission UI opens settings only on explicit click, checks current trust without prompting and disables activation until trusted. Windows untouched. Local signing setup, compilation and permission persistence verification pending; no hosted builds/tests.

## 48. Approved icon margin refinement

Owner approved 76% internal symbol coverage relative to the rounded tile for the intended Focal identity. Update outer square centerline from 52.48 to 47.88 units in the SVG and both native generators, keeping nested ratios, gradient, strokes, optical small-size variants and macOS 84% outer artwork scale. Update supplementary PNG/ICO exports and documentation. No repository, binary, bundle identifier, signing identity, preference path or displayed application name changes in this margin-only pass. Native builds and visual checks remain pending on target machines.

## Ergasterion — 2026-12-11

Adopt the owner-approved [Canon local development root](https://github.com/d-grigoropoulos/canon/blob/main/engineering/README.md#approved-local-development-root--ergasterion-2026-12-11): macOS `~/Ergasterion/focal`, Windows `C:\Ergasterion\focal`. Preserve Git history, local changes, signing identities and application data. Owner moves existing checkouts locally after collision checks; no automatic relocation. Existing platform scope and build behavior unchanged. No native build, test or local move performed. Focal is the intended checkout name; repository and application identity remain unchanged until their separate rename.

## 49. Focal identity migration (2026-12-11)

Owner requested the full rename including file names. Focal is the active application brand; lowercase focal is the Cargo package, binaries, assets and Ergasterion checkout. Historical entries above refer to former Inchception names and are superseded for current commands. Current Mac bundle is target/macos/Focal.app; Windows target/release/focal.exe and focal-launcher.exe; CLI focal-cli. Preserve com.inchception.local bundle identifier, existing local signing configuration and Windows preference/calibration directories. Accept legacy signing environment variable as fallback. Existing artifacts are retained, quit old app before building and update old shortcuts. GitHub repository rename requires repository administration capability; current remote retained until renamed. No version bump, local build, test, or release publication. Source migration verified by inspection; native validation pending.

## 50. macOS compact UI and edge-clipping safety — 0.1.1 (2026-12-11)

Owner approved refinements and reported active-window edges appeared cut off in previous testing. Exact app, scaling and matte state not supplied. Likely source issues: closeEnough tolerance permits edge overlap, and successful AX setters do not guarantee actual size. Fit with six logical points clearance and require actual focused AX frame inside a three-point inset before showing matte; hide overlays while mouse buttons are down, focus is unsupported/unverified, or fit fails. Keep bounded retries, original placement tracking, existing display scope and recovery paths. The 300 ms timer means transient clipping remains possible; shadows are not guaranteed inside AX bounds. Nominal workspace dimensions unchanged. Native compact scrollable panel, larger live preview with centimetres and selected display, single state-aware primary action, advanced display/appearance/save, menu symbol and local Shift-Command-E; retain app list and floating restore. Resolution sizing, global shortcuts and animation deferred; no new multi-monitor work. Bump patch 0.1.0 to 0.1.1, bundle build 2; synchronized Cargo manifest/lock, plist and current docs. GitHub repository now accessible at d-grigoropoulos/focal. No local compilation, runtime tests or distribution performed. Source review only; run macos/README.md acceptance locally. Existing signing ID, storage and bundle identifier retained.

## 51. macOS consolidated sizing and safety milestone — 0.2.0 (2026-12-11)

Owner requested more changes for one local acceptance session. Add inches/logical-resolution modes with editable presets/custom dimensions and saved independent values. Reuse shared Rust centered_pixels via CLI --pixels; inexpensive live Swift preview checks identical rounded geometry at save/activation. Reject invalid or too-small geometry and disable activation until valid; preview width/height ratios independent and physical cm estimated from host diagonal. Hide matte on app activation until actual containment verified. Float Restore only in a visible corner outside workspace, else menu bar fallback. Retain prior 0.1.1 safety clearance and bounded retries, no global shortcuts, no new monitor management. Version milestone 0.2.0, bundle build 3; manifest, lock, plist, current docs synchronized. Source review only: no local compilation, native tests, CI or publication. See consolidated acceptance checklist in macos/README.md. Windows behavior unchanged except additive CLI and version metadata.

Review follow-up within the 0.2.0 candidate: match Rust's ratio-first arithmetic exactly, reject malformed resolution strings with extra separators, add CLI contract tests for local execution, and point current README to the consolidated checklist. No tests executed remotely.

## 52. Final pre-acceptance reliability pass — 0.2.1 (2026-12-11)

Owner requested additional advances before consolidated Mac testing. Add session-only live matte toggle in panel and menu, explicit matte off/paused/visible menu status, preserve saved activation preference on Restore. Only query AX mutability when an attribute must change; allow a fixed-size window that fits to be moved. During restoration discard confirmed invalid/closed elements or terminated apps only; uncertain errors keep saved placements for Retry restore. Patch version 0.2.1 and bundle build 4; synchronized current metadata, README and acceptance checklist. No global hotkeys, multi-monitor expansion, Windows adapter changes, native build, test, CI or distribution. Source inspection only; freeze feature scope for local acceptance.

## 53. Permanent macOS installation — 0.2.1 (2026-12-11)

Owner approved `/Applications/Focal.app` as permanent runtime location and explicit install option. Preserve com.inchception.local, configured local signing identity, legacy preference storage and source artifact. Add `macos/build.sh --install` and standalone `macos/install.sh`: reject ad-hoc installation, quit normally first, validate signed identity and bundle, stage copy on destination volume, verify and replace with rollback retention, no automatic sudo or security changes. Owner reports Accessibility still not enabled; cause remains undiagnosed. Direct owner to authorize only installed copy and inspect actual code identity/path; do not modify TCC or claim permission persistence. Build tooling only; no app version increment, native compilation, installation, test or publication from this session.

## 54. macOS acceptance and corrective patch — 0.2.2 (2026-12-11)

Owner reported installed Focal Accessibility working after local troubleshooting; precise tested commit/hardware not supplied. Submitted 0.2.1 acceptance: 11 pass, 3 fail, 3 skip; see docs/macos-test-results-2026-12-11.md. Failed light/dark, live preview and persistent matte clipping; matte-off edge fitting and restore passed. Potential clipping cause AppKit panel repositioning is a hypothesis, not confirmed. Explicit unconstrained borderless frames, validate actual overlays against expected non-overlapping strips before/after ordering and while verifying focus; hide on mismatch, report blocked geometry. Matte-only 12/8 logical-point fit/verification clearance; off unchanged 6/3. Explicit window appearance, effective-appearance redraw and Canon canvas/panels; preview uses active field editor and post-selection redraw, multiline sizing info. Keep signing identity, install path, bundle identifier, existing recovery and platform scope. Patch 0.2.2 bundle build 5; local compile/runtime/retest and persistence pending, no cloud build/test or distribution. Do not reset Accessibility preemptively.
