# FrameScope

**Compare gaming performance, not just average FPS.**

FrameScope is a small, dependency-free, local-first browser application for comparing two frame-time captures. Open `index.html` directly in a modern browser. No installation, account, upload, or backend is required.

![FrameScope with synthetic demo data](docs/preview.png)

## Quick start

1. Open `index.html` to explore clearly labeled synthetic demo captures.
2. Import a baseline CSV and a candidate CSV. Each should have one frame duration per row (milliseconds); `FrameTimeMs` is the canonical header.
3. Compare average FPS, slow-frame metrics, percentiles and the frame-time timeline. Lower frame-time percentiles and fewer long frames are generally preferable.
4. Use one process/swapchain per input; mixed captures with conflicting explicit application, process or swapchain identifiers are rejected. Captures without complete identifiers cannot be verified automatically. Capture both runs on the same hardware, scene, settings and measurement duration. Repeat runs before attributing differences to a configuration change.

Try `examples/synthetic-baseline.csv` and `examples/synthetic-candidate.csv` as a pair. Input limits: 16 Mi UTF-16 code units, 500,000 nonblank data rows, up to 256 columns. Files need an explicit supported frame-duration header.

```csv
FrameTimeMs
6.2
6.8
7.1
17.2
6.0
```

## Metrics

- Average FPS = 1000 / mean frame time in milliseconds (not mean instantaneous FPS).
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

## Project goal

A small practical developer tool built for a portfolio using AI-assisted development and reviewed against tests. The focus is reproducible measurement, useful visualization and straightforward deployment.