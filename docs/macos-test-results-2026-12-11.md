# macOS acceptance — Focal 0.2.1, 2026-12-11

Owner-submitted manual acceptance of the installed app. Accessibility was reported working before the session. Exact source revision, macOS version, display scaling and affected apps were not supplied. No observations entered.

| Check | Result |
|---|---|
| Compact layout and scrolling | Pass |
| Light and dark appearance | Fail |
| Live workspace preview | Fail |
| Inches and resolution sizing | Pass |
| Advanced settings | Pass |
| Move windows beyond all four workspace edges | Pass |
| Resize windows beyond the workspace | Pass |
| Entire title bar and window borders remain visible | Pass |
| Switch between applications | Pass |
| Test an application with a large minimum window size | Skip |
| Black matte appears correctly | Pass |
| No persistent clipping with matte enabled | Fail |
| Live matte toggle from menu bar | Pass |
| Floating Restore button | Pass |
| Original window positions restored | Pass |
| Settings retained after quitting and reopening | Skip |
| Accessibility retained after quitting and reopening | Skip |

11 passed, 3 failed, 3 skipped. 11/14 completed checks passed. This is partial manual acceptance, not full runtime validation. The 0.2.2 source candidate targets the three failures; its corrections have not been locally verified. Test the failed and skipped cases and regress the passing cases. Check Accessibility across a signed rebuild/install without resetting permissions first.
