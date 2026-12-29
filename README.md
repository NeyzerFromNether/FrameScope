# FrameScope

**Compare gaming performance, not just average FPS.**

FrameScope is a small local-first Windows recorder and offline browser dashboard for comparing frame-time captures. The Rust launcher uses Intel PresentMon Console Application for capture; the dashboard needs no server, account, upload or additional browser dependencies. Open `index.html` directly to use the original CSV-only workflow.

![FrameScope comparing two real controlled Direct3D test captures (not game data)](docs/recorded-report.png)

![Native recorder with three real controlled test captures](docs/recorder.png)

## Windows recording workflow

1. Run `framescope.exe` from the portable folder (keep `tools/PresentMon-2.6.1-x64.exe` and dashboard files beside it).
2. Press **Play** to begin the collector, then play normally. By default the target is `deadlock.exe`; enter another game executable name if appropriate. FrameScope does not launch or modify the game.
3. Press **Stop** when ready. Each valid session is saved to a new local numbered recording; choose two saved recordings to open the comparison.
4. The recorder intentionally excludes a live browser, overlay and game hooks. Raw captures stay local. If access is denied or no valid frames are produced, the recording is not presented as a successful result. Use Stop or normal window close; forced termination or power loss can interrupt capture and leave an incomplete recording (or an orphaned collector).

Use similar gameplay conditions when comparing; hour-long sessions with different scenes are descriptive measurements, not controlled causal experiments. Recordings must contain a single process/swapchain: mixed streams are rejected instead of merged. Analysis supports 2,000,000 valid frames and up to 32 MiB normalized CSV per recording; longer captures can exceed these limits, in which case raw data remains local for troubleshooting.

## CSV-only quick start

1. Open `index.html` to explore clearly labeled synthetic demo captures.
2. Import a baseline CSV and a candidate CSV. Each should have one frame duration per row (milliseconds); `FrameTimeMs` is the canonical header.
3. Compare average FPS, slow-frame metrics, percentiles and the frame-time timeline. Lower frame-time percentiles and fewer long frames are generally preferable.
4. Use one process/swapchain per input; mixed captures with conflicting explicit application, process or swapchain identifiers are rejected. Captures without complete identifiers cannot be verified automatically. Capture both runs on the same hardware, scene, settings and measurement duration. Repeat runs before attributing differences to a configuration change.

Try `examples/synthetic-baseline.csv` and `examples/synthetic-candidate.csv` as a pair. Input limits: 32 Mi UTF-16 code units, 2,000,000 nonblank data rows, up to 256 columns. Files need an explicit supported frame-duration header.

```csv
FrameTimeMs
6.2
6.8
7.1
17.2
6.0
```

## Metrics

- Average FPS = 1000 / mean frame time in milliseconds (not mean instantaneous FPS). Native recordings use PresentMon `MsBetweenPresents` (application present-to-present timing); this is not guaranteed to equal monitor-displayed FPS, especially with dropped or generated frames.
- 1% and 0.1% low = 1000 / mean of the slowest ceil(1% or 0.1%) frame durations. Very short captures make these estimates unstable; tools may use different definitions.
- P95/P99 are linearly interpolated frame-time percentiles; lower is better.
- Long-frame counts use explicit thresholds at 33.33 and 50 milliseconds. They are descriptive and not a universal definition of stutter.

## Development

Node.js 24+ is recommended for the built-in test runner. There are no package dependencies.

```sh
npm test
# Optional: installed Chrome/Edge; set CHROMIUM_PATH if necessary
npm run test:browser
```

The app processes CSV text locally, with no external assets, network requests or telemetry. Imported logs are not included in the repository. Demo captures are synthetic, not actual Deadlock benchmark results.

## Build the Windows recorder

Install the Rust MSVC toolchain and Visual Studio C++ Build Tools, then run `.uild-native.ps1` from this repository. For a portable package, put the official [PresentMon 2.6.1 x64 console asset](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) into `tools/`, then run `.uild-native.ps1 -BundlePresentMon`. The script verifies the pinned SHA-256. See `docs/third-party.md`.

## Project goal

A small practical developer tool built for a portfolio using AI-assisted development and reviewed against tests. The focus is reproducible measurement, useful visualization and straightforward deployment.