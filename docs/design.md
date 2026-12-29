# FrameScope 0.1 design

## Goal
Compare two reproducible frame-time captures, particularly when tuning game settings. Keep the tool small and genuinely usable: a browser tab with local CSV input, a clear frame-time timeline, a comparison table and honest measurement definitions.

## Approach
- A static browser app is selected: no persistent service, account, Electron shell, network or package dependency. It can also be hosted later as ordinary static files.
- A native desktop application would introduce another distribution target and packaging burden; a server would unnecessarily transmit logs. Both are out of scope.
- `core.js`: a testable, independent data parser and statistics module; browser and Node both consume the same implementation.
- `index.html`, `styles.css`, `app.js`: accessible monochrome presentation, file input, chart and comparison. Data is kept in memory and demo fixtures are explicitly synthetic.
- `tests/`: deterministic tests for the mathematical contract and representative parser cases. A separate browser smoke test validates the actual local entry point.
- `examples/`: synthetic CSV data for trying two independent files.

## Acceptance
1. Open from disk without a network or server.
2. Import two known frame-duration files and report correct statistics; reject ambiguous/wrong-unit inputs.
3. Display violations of 33.33 ms and 50 ms clearly, and preserve long-frame spikes in the timeline.
4. Provide understandable errors, keyboard file input, and usable narrow and wide layouts.
5. Run the core test command and a browser smoke test; document the actual observed results and known limitations.
6. Only publish the reviewed, intended files; do not include personal paths, real logs, credentials or other projects.

## Non-goals
Live FPS capture, anti-cheat integration, driver modification, automatic game config optimization and statistical proof of causation. The tool analyzes measurements; it does not promise increased FPS.