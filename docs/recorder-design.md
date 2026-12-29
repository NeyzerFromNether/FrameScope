# FrameScope 0.2 — manual recording

User-approved correction: there are no A/B launch profiles, fixed benchmark times, or automatic game starts. **Play starts the recorder**, the user plays normally, **Stop ends recording**, and the local library preserves Record 1, Record 2, etc. Pick two completed captures to compare in the existing offline dashboard. No background browser, live overlay, automation of game input, modification of game files, or interaction with anti-cheat.

## Implementation
- A native Windows Rust launcher presents Play, Stop, an optional process executable name (default `deadlock.exe`), recording status and recent captures. Native code uses the portable console version of Intel PresentMon 2.6.1, with no installation or service and no DLL injection. The collector filters on the targeted executable and disables additional telemetry where supported.
- The collector runs in its own uniquely named ETW session. Stop targets only that session, waits for completion and checks raw CSV output before exposing a recording. The game is never terminated by the application.
- Data is stored locally in numbered directories; the raw measurement is retained for troubleshooting. A compact normalized frame-duration CSV is generated after recording, not live. Mixed process/swapchain logs must not be silently merged; detect/reject or separate them explicitly. A long capture can exceed the old 500,000-frame analysis cap; support up to two million frames in the normalized report and report any limits clearly.
- The report copies the local 0.1 dashboard assets with explicit capture data. Opening the report is optional, after Stop, and no data leaves the computer.
- Failure handling: access denied is surfaced, not bypassed; raw capture remains local; incomplete records do not appear in the comparison library. Only the exact collector ETW session created by FrameScope may be stopped.

## Test gates
- Unit tests for CLI arguments, record numbering, file handling, CSV normalization, and report encoding.
- Real standalone PresentMon measurement against a benign, controlled Direct3D sample (when ETW permissions permit), not an online game.
- Verify recording can start and stop by user action and that two distinct local records can be compared.
- Capture actual RAM/CPU measurements of launcher and collector if the recorder can run. Never equate a synthetic test with measured gaming FPS or anti-cheat guarantees. No Deadlock launch or configuration changes during development.

Sources: https://github.com/GameTechDev/PresentMon/blob/main/README-ConsoleApplication.md and https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1 .