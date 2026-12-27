# M10 acceptance record

Status in progress. See the [gates](M10.md) and [live checklist](../validation/m10/progress.md).

The M9 delivery 37401946ab82b1c9e8b7636c38f3fabdb5a9d8975b22cb18395d5521f575e810
passed [Windows](https://github.com/ananwanan/AnovaFiles/actions/runs/51940144211).
The tree-identical merge aa28571899c21115c58f609681c81c372342d1daeed2b6ad095308870ada1295
passed [Windows](https://github.com/ananwanan/AnovaFiles/actions/runs/51945624454).
Both were queried by full hash before starting M10.

## Measurement protocol

Use Release binaries with the locked Windows toolchain. Verify counts and
content before accepting performance results. For ordinary scrolling require
p95 under 33.3 ms in an active continuous scroll interval. Report stalls,
isolated cold starts and uncontrolled cache effects separately. Require
no stale publication or writes past a sentinel. Resource sampling must
cover warmup and repeated work, report high water and post-warmup trends
and investigate sustained increases. Any crash, integrity mismatch, orphan
or unresponsive five-second window probe fails a soak. Run the same
deterministic seed for 300, 1800, 7200 and 28800 second checkpoints.
A shorter run cannot certify a longer one. Keep all fixtures disposable.
