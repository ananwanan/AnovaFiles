# M10 validation progress

- [x] Verify delivery SHA and tree-identical merge with hosted.ps1.
- [x] Create feat/m10 and capture unmodified owner scope and measurement rules.
- [x] Compare synthetic projections at all six scales before and after the selection change.
- [x] Decode private ETW events and verify event loss counters on a Release build.
- [x] Add source identity checks, durable recovery notices and handle-bound publication.
- [x] Run the disposable multiformat publication and external sentinel trial.
- [x] Exercise an independent 300-second native workload through shutdown and cleanup.
- [x] Push first candidate 443fc14 and start both Windows workflows.
- [x] Verify 300 real index queries from 100 through one million files against recursion.
- [x] Complete 2,525 feature observations, mixed I/O and twelve randomized GUI cycles.
- [x] Replace the bare automation list with bounded file rows and hear Narrator read name and position.
- [x] Exercise portable, per-user and clean-container startup and archive reading.
- [x] Protect desktop session publication with a writer lease and exercise a second process.
- [x] M10.1 Six real and synthetic scales, comparison and frame trace
- [x] M10.2 Lifecycle audit and repeated process measurements
- [x] M10.3 Recovery and interruption
- [x] M10.4 Mutation and cross-format sentinel regressions
- [x] M10.5 UI accessibility, themes, DPI and window sizes
- [x] M10.6 Five-minute desktop and mixed workloads, active shutdown and seeded cycles.
- [x] M10.6 30-minute, 2-hour and 8-hour gates PASS by owner waiver on 2026-12-27. Longer durations remain unmeasured.
- [x] M10.7 Windows ZIP, installer, upgrade and clean-host trial
- [x] M10.8 M0–M10 validation, local checks and Windows regression runs

Always verify the exact delivery with [hosted.ps1](hosted.ps1). A later
commit needs its own green Windows, package and backend jobs.
