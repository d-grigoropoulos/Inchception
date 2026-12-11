# macOS prototype — 42-inch to 32-inch

## Scope

A locally built native AppKit application using the existing Rust geometry CLI. Default physical diagonal 42 inches, target 32 inches. Assumes the same aspect ratio and a uniform active panel. On a 3840 × 2160 panel this corresponds to approximately 2926 × 1646 physical pixels, centered at (457, 257). With a 1920 × 1080 logical-point desktop, the equivalent region is 1463 × 823 points. macOS scaling is not changed.

## Local build

Requirements: macOS 12 or later, Git, Rust stable (1.85+), and Xcode Command Line Tools.

```sh
xcode-select --install  # only if not installed
mkdir -p ~/Ergasterion
cd ~/Ergasterion
git clone https://github.com/d-grigoropoulos/focal.git focal
cd focal
bash macos/setup-signing.sh  # list valid identities; follow setup below
# bash macos/setup-signing.sh FINGERPRINT
bash macos/build.sh --install
open /Applications/Focal.app
```

For an existing checkout, use `git pull --ff-only` instead of cloning. Quit the app before rebuilding. The local script bundles the Rust helper and icon and signs them with the selected persistent local identity. Complete the one-time signing setup below before building. Ad-hoc signing is available only as an explicit temporary option.

## First use

1. Select the external 42-inch display. Check the physical diagonal (some nominal 42-inch panels are 41.5 inches).
2. Keep 42 / 32 as defaults or enter your measured diagonal.
3. Click Grant Accessibility access. In System Settings → Privacy & Security → Accessibility, enable the installed `/Applications/Focal.app`. Relaunch if needed.
4. Enable workspace. Matte is off on a fresh install and optional; an existing saved preference is preserved. Focus an ordinary app window (Finder, TextEdit, Safari). The prototype confines the focused resizable window after mouse release, preserving size where possible and shrinking only when necessary.
5. The floating Restore button or menu bar ▣ → Restore workspace disables confinement, removes matte and attempts restoration of tracked windows. The menu bar also offers Show Focal and Quit.

## Safety and limitations

- No virtual display, driver, resolution change, input interception, cursor confinement or screen recording permission.
- This is a focused-window prototype, not full desktop confinement. Other windows may remain outside until focused. Native full-screen Spaces are excluded; Space or display changes stop the session. Menu bar/Dock remain macOS-managed, with a work-area check before enabling. Matte strips are click-through and cover only the chosen screen.
- Accessibility APIs may be denied, slow, or unsupported by individual apps. Requests are bounded, and restoration is best-effort. Up to 64 modified windows are tracked in memory. Quit normally; a crash or force quit can lose saved placements. Restore retries are available for known failures.
- No claims of working macOS behavior until compiled and tested on the actual Mac. This source is uncompiled here per local-only build policy.

## Manual acceptance

On the target Mac: verify display selection, 42/32 preview, measure the physical region (32-inch diagonal), move/resize Finder and TextEdit outside the area, focus each, test new windows, test the floating Restore button, confirm original positions, try changing Spaces and disconnecting the external display. Check that the other monitor is unaffected. Test with matte off first. Native fullscreen is not managed.

## Shared interface

The Mac settings panel follows the common Workspace / Applications layout. Its live running-application list is informational, not a selectable window fitting control. Save as default validates the geometry and stores it locally without enabling workspace. See [shared design](../docs/interface.md).

## Next phase: macOS UI evaluation

The Mac panel now has a native icon-based running-application list with status and preserved selection, visible Accessibility permission status, workspace state, physical/desired size controls, System/Light/Dark appearance and a clearer preview distinguishing logical points from estimated display-mode pixels. Selection in the application list is informational only, not a fit command. Start with matte off; enable it after basic workspace and Restore behavior are checked. UI appearance and local compilation have not yet been verified. Multi-monitor enhancements are deferred. The reported pixel dimensions reflect the active Core Graphics display mode, which can differ from the physical panel's native resolution under scaling.

The macOS icon generator includes an 8% transparent optical margin around the approved artwork. Quit and rebuild locally to refresh the bundle icon. If the Dock retains the old icon, quit and relaunch or remove and re-add the Dock item.

## Persistent local signing (Canon)

Follow [Canon's macOS signing convention](https://github.com/d-grigoropoulos/canon/blob/main/engineering/macos-signing.md). Keep the existing bundle identifier `com.inchception.local` and the permanent installed bundle path `/Applications/Focal.app`. In Keychain Access, use an existing Apple Development signing identity or create a self-signed certificate using Certificate Assistant > Create a Certificate: name `Focal Local`, Identity Type Self Signed Root, Certificate Type Code Signing. Keep the private key in your local keychain. Check signing trust for that certificate if needed; do not change unrelated trust settings.

Run `bash macos/setup-signing.sh` to list valid identities. Copy the 40-character fingerprint of your chosen certificate and run `bash macos/setup-signing.sh FINGERPRINT`. This saves only the public fingerprint outside the repository in `~/Library/Application Support/Inchception/signing-identity`. Future builds reuse it; `FOCAL_SIGN_IDENTITY` can explicitly override it. The build validates the identity, signs helper then bundle, verifies signatures, and reports the designated requirement and changes from the previous build. No silent fallback. `bash macos/build.sh --adhoc` is an explicit temporary alternative, not a persistent permission solution.

After switching signing identity, quit the app, remove only its stale Accessibility entry, add the current app bundle and enable access. Relaunch. The permission button opens settings on demand, while Enable workspace is disabled until trusted. Compare `codesign -d -r- /Applications/Focal.app` before and after another rebuild and check that Accessibility remains granted. Permission persistence is not guaranteed by signing alone. No certificates, keys or passwords are committed.

## Focal migration

Formerly Inchception. Existing checkouts keep their Git history and remote; use the lowercase `focal` directory under Ergasterion. Quit both old and new applications before rebuilding. The old bundle/executables are not automatically deleted; launch the new Focal artifact and update shortcuts. Bundle identifier and legacy local preference/signing storage remain unchanged for compatibility. The bundle path change may require one-time Accessibility reapproval. No new native validation yet.

## Local acceptance — 0.1.1

Current source candidate, not locally verified. Use the existing signed build command. Verify a 42-inch to 32-inch region and correct centimetre/point/pixel preview; check compact layout and scroll access to advanced settings on the MacBook Air. Check the single Enable/Restore action and menu-bar state, and Shift-Command-E while Focal is focused (not a global shortcut). Test Finder, Safari and a window with a minimum size larger than the workspace. With matte off, drag and resize each edge; confirm full title bar and borders stay visible. Repeat with matte on. After mouse release, verify all edges, including corners, remain visible; if the app resists fitting, the matte must stay off rather than obscure content. Check application switching, unsupported windows, permission changes and restore of original placements. The 6-point fit clearance (3-point strict verification clearance) does not change the nominal physical workspace. Matte safety is based on the focused AX frame sampled by the existing 300 ms timer; transient clipping between samples and window shadows may still occur. Report app, display scaling and matte state if clipping persists. No animations or new sizing modes in this pass.

## Consolidated macOS acceptance — 0.2.2

0.2.2 source candidate; not yet locally built or accepted. The preceding 0.2.1 report is recorded in [macOS test results](../docs/macos-test-results-2026-12-11.md). Quit Focal, pull main, run `bash macos/build.sh --install && open /Applications/Focal.app` from `~/Ergasterion/focal`. Retain the signing identity and bundle identifier. Test in one session:

1. Open on the MacBook display; confirm compact panel, scrolling, advanced settings, version and light/dark appearance. Check Accessibility status.
2. Select the intended display and enter physical/desired inches (e.g. 42/32). Compare physical dimensions, logical points and reported pixels. Enable with matte off; drag Finder, TextEdit and the previously clipped app across each edge, release, and check title bar and resize edges. Confirm six-point fit clearance with matte off; twelve-point fit clearance with matte on.
3. Enable matte on a new session. Check focus changes, resizing, dragging and an app with a minimum size larger than the workspace. Matte should pause when containment cannot be verified; brief transitions may occur with the 300 ms timer. It is not a guarantee of shadow containment or all-window confinement.
4. Restore via floating button and status menu; check original frame. For a nearly full workspace, floating button may be omitted if no safe corner exists. Test Shift-Command-E while Focal is active (not global).
5. Select Logical resolution, choose 1280 × 720 or a custom smaller size that fits the current logical desktop; check non-host-aspect rectangles and invalid/oversized input. The mode uses logical points, not a physical pixel-mode change. Verify exact preview/activation agreement. Switch back to inches, confirm saved inputs remain. Restart to confirm last valid settings and appearance persist.
6. Repeat persistent signing rebuild and permission check. Record app, scaling, matte state and whether any clipping remains. Restore before quitting. No multi-monitor enhancements in this candidate.

### Additional live-matte checks in the same session

- Toggle Show matte / Hide matte from the status menu while the workspace is active. Confirm no window is restored or moved solely because of the toggle; matte reappears only after verified containment. The active-session toggle does not replace the saved activation preference.
- Check the menu readout distinguishes matte off, visible and paused. Try a fixed-size window that fits: it may be moved if position is writable without requiring a size setter.
- If an app temporarily fails to respond during restoration, check that Focal retains a retry option instead of discarding its saved placement. Avoid deliberately force-quitting an app or changing security permissions just to exercise this check.

## Permanent installed location — owner approved

Use `/Applications/Focal.app` for normal operation. `target/macos/Focal.app` remains the signed development artifact. Quit both copies normally. `bash macos/build.sh --install` builds, verifies, then installs; `bash macos/install.sh` installs an already-built, persistently signed artifact without recompiling. A plain build remains build-only; `--adhoc` is temporary and cannot be combined with `--install`. The installer copies without resigning, verifies bundle identifier and configured signing certificate, stages on the destination volume, retains the previous bundle until the new installed signature verifies, and attempts rollback on failure. If rollback cannot finish, it reports the recovery path and retains the backup. No automatic sudo, unrelated deletion, security changes or upload. If /Applications is not writable, use a suitably authorized account or copy the verified bundle via Finder with explicit authentication. Do not run both copies. On the first move to Applications, quit Focal, remove only stale Focal/Inchception entries in Accessibility if necessary, add `/Applications/Focal.app` and enable it, then launch that exact path. If access remains denied, verify the signature, designated requirement and running executable path; do not loop authorization prompts or change unrelated permissions. Rebuild/install twice and check unchanged designated requirement, valid signatures and retained Accessibility. Installation, rollback and permission persistence remain unverified until tested locally.

### Focused 0.2.2 retest

Before rebuilding, quit normally and check `codesign -d -r- /Applications/Focal.app`; compare after signed build/install and launch. Do not reset authorization preemptively. Confirm appearance picker applies System, Light and Dark to entire panel and native controls; verify contrast. In each sizing mode type values without pressing Return, select presets and check diagram and readouts change; test invalid input and recovery. Confirm actual preview/activation geometry agrees. With matte off, repeat baseline edge fitting. With matte on, check all four edges and corners after mouse release, and toggle matte while running. The 12-point target and 8-point verification clearance apply only when matte is enabled; matte-off 6/3 clearance unchanged. The nominal physical region is unchanged. Actual overlay frames must match requested strips, stay inside host and have no positive-area intersection with workspace; mismatch hides matte and shows 'matte geometry blocked'. Floating Restore is also checked after ordering. Report affected app, exact edge, macOS version, display size/scaling, and whether clipping is window content, border or shadow. A 300 ms sampling delay and non-focused windows remain limitations. Retest the three skipped items as well.
