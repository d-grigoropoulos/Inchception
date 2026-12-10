# Windows local acceptance tests

Run on the actual Windows machine only. These instructions do not constitute a passed test. Save work in other applications before testing; use ordinary non-elevated windows such as File Explorer and Notepad. Never test with unsaved important documents. No hosted builds.

## Build and record the baseline

Close Inchception and its launcher. In PowerShell 7:

```powershell
cd C:\Development\Inchception
git pull --ff-only
git rev-parse --short HEAD
cargo test --locked
.\update.ps1 -NoLaunch
Start-Process .\target\release\inchception.exe
```

Record Windows version, monitor resolution, display scaling, actual physical diagonal, and commit. If Cargo fails, stop and send the full error or target/inchception-build.log. Do not mark later tests as passed.

## Acceptance checklist

| ID | Test | Expected |
| --- | --- | --- |
| UI-01 | Launch, select System, Light, Dark; restart | Appearance persists and labels remain readable; native combo chrome may differ |
| UI-02 | Select physical and desired diagonals, type 31.5 | Preview updates; decimal inputs remain editable |
| UI-03 | Switch inch → custom pixels → preset → inch → custom | Inch and custom values survive switching; pixel controls only visible in custom |
| UI-04 | Save default and restart | Sizing preference persists independently of appearance |
| UI-05 | Expand/collapse calibration | No clipped controls; ruler hides on collapse |
| UI-06 | Open, minimize, maximize, close apps | List updates with icons/state; selection stays on same window when possible |
| UI-07 | Close an unfitted selected window | Selection clears and preview uses panel monitor again |
| FIT-01 | Select normal window, Fit, Restore | Centered region and original placement restored |
| FIT-02 | Fit a maximized and then a minimized window | Async restore then fit; original maximized/minimized state restored |
| FIT-03 | Enter target larger than host | Clear validation error; no target resized |
| FIT-04 | Fit, enable virtual maximize, use native maximize repeatedly | Window returns to workspace; disabling/Restore works |
| WS-01 | Enable workspace with two ordinary windows | Smaller windows retain size where possible; oversized windows confined |
| WS-02 | Drag beyond workspace and release | Window returns within workspace; no interference during drag |
| WS-03 | While workspace/virtual/matte is active | Sizing fields locked; Restore and emergency hotkeys remain usable |
| WS-04 | Ctrl+Alt+Backspace with workspace active | Workspace ends and original placements requested |
| WS-05 | Enable matte, click floating Restore | Matte removed; underlying session restored |
| WS-06 | Enable matte, Ctrl+Alt+M | Matte only removed; window sizes unchanged |
| WS-07 | If two displays: select window on second display, preview, enable workspace | Preview and workspace use selected window monitor; other display unaffected |
| WS-08 | If two displays: move panel during active workspace | Preview remains fixed to active geometry |
| WS-09 | Normal quit with active modes | Restoration attempted; failures reported and retry offered where applicable |
| PHY-01 | Measure the simulated 32-inch diagonal | Approx. 81.28 cm when physical monitor size and calibration are accurate |

For a 55-inch 2560×1440 host and 32-inch target, expected geometry is 1489×838 pixels at (535,301), relative to the monitor. For 42-inch 3840×2160 host and 32-inch target, expected is 2926×1646 at (457,257). Actual panel diagonal, aspect ratio, display scaling and taskbar constraints matter. Restore is best-effort; do not assume the OS accepted request means observed placement is exact.

Record each test as Pass, Fail or Not tested, plus observed behavior and screenshots where helpful.

## Recorded results

[2026-12-10 user-reported manual acceptance](windows-test-results-2026-12-10.md): 14 of 17 shorter checklist items passed, 3 untested, zero reported failures. This does not mark the entire detailed checklist above as passed.

## Deferred regression checks for the responsiveness pass

In the next local acceptance phase, verify preview updates on typing, selection, panel movement and display changes; reopening a minimized panel refreshes the list; workspace and virtual maximize remain active when the panel is minimized; system theme changes do not suppress work-area safety checks; unrelated settings changes do not remove an otherwise valid matte; actual display changes cancel pending fit and remove matte. Record results separately from the earlier 14 reported passes. No additional tests were run for this pass.
