# Tasks

## 1. Build

- [x] 1.1 `opendj-timecode` crate: xwax decoder port, all timecodes, Kalman speed filter, generator, tests against xwax C
- [x] 1.2 Engine: per-deck timecode inputs, decode in the callback, position-following into the scratch path, Mixxx controls (behind a feature that openDJ Lite leaves out, since the decoder is GPL-3.0-only)
- [x] 1.3 Modes: absolute / relative / constant, needle drop, lead-in, cueing, needle-lift handling, passthrough
- [x] 1.4 UI: Settings › Audio › Vinyl with calibration and signal scope, deck mode badges
- [ ] 1.5 Hardware tuning: latency measurement, filter tuning, per-mixer channel presets
- [ ] 1.6 Update the matching user guide page in website/book/src/guide

## Workflow follow-up

- Archive the change once its PR is merged, so the main specs take its requirements.
