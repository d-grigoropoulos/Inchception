# Windows manual acceptance report — 2026-12-10

Source: user's submitted local Windows test results (17-item in-chat checklist). Tested executable commit, Windows version, hardware and scaling were not supplied with this report. These results are user-reported, not independently reproduced or proof that the longer acceptance checklist or Cargo suite was run.

**14 passed, 0 reported failures, 3 untested.**

| Category | Test | Result |
| --- | --- | --- |
| Interface | Light and Dark appearance | Pass |
| Interface | Physical and desired size dropdowns | Pass |
| Interface | Custom inches | Pass |
| Interface | Save and reload defaults | Pass |
| Interface | Application list and icons | Pass |
| Interface | Advanced display settings | Pass |
| Window management | Fit and restore window | Pass |
| Window management | Fit maximized window | Pass |
| Window management | Fit minimized window | Pass |
| Window management | Virtual maximize | Pass |
| Window management | Multiple-window workspace | Untested |
| Window management | Window confinement after dragging | Untested |
| Matte and safety | Black matte | Pass |
| Matte and safety | Floating Restore button | Pass |
| Matte and safety | Ctrl+Alt+M | Pass |
| Matte and safety | Ctrl+Alt+Backspace | Untested |
| Matte and safety | Restore on application exit | Pass |

User observation: "didn't test for all".

## Next local test

Save work, use two ordinary non-elevated resizable windows on the same display, and note their original positions. Restore any individual-window fit first. Leave matte off. Select a smaller valid workspace and enable Workspace. Check that oversized or outlying windows are confined and already-fitting windows retain their dimensions. Drag one partly outside the region and release; verify confinement. Press Ctrl+Alt+Backspace and check original placements. If the hotkey does not work, use Restore workspace in the control panel. Do not mark any of the three as passed until observed.

Additional full-checklist items (including multiple monitors, physical accuracy, specific invalid input cases, high contrast and session geometry locks) remain unverified unless separately reported. All builds/tests are local. See [full acceptance checklist](windows-acceptance.md).
