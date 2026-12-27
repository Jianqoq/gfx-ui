# FinancialChart sequential CPU traversal

Measured 2026-10-12 on Apple M5, native Metal, macOS 27.0.1, Rust 1.99.0, release builds.
The optimization removes redundant searches and scattered access in the existing bounded chart
window. It retains the exact UTC data, public API, immutable contiguous OHLC/value storage, and
the same Tileink GPU renderer.

## Implementation and semantics

Each cached axis/layer entry owns its key and painter together; removing a layer removes the whole
entry. Series chunks likewise share one entry with their geometry key, immutable data window and
pan basis. This removes invalid partially initialized cache states and their `expect` branches
without changing cache invalidation or painter reuse. Empty liquidity data remains an intentional
absence of that layer.

- Auto price fitting reduces only the visible primary slice and corresponding secondary UTC
  slices, instead of visiting every resident observation and binary-searching its primary index.
  The presentation-mode decision is outside the per-bar reduction.
- Dense secondary painting and alignment validation advance a forward cursor over primary bars;
  missing slots seek in the remaining sorted slice. Window construction no longer allocates and
  hashes a copy of all primary timestamps. One immutable resident owner stores every series and
  the validated primary index/OHLC view. Snapshots clone one owner; the typed view shares the
  original bar allocation. Primary reads need no enum match, and equality compares authoritative
  series once rather than comparing derived primary metadata a second time.
- Retained chunk reconciliation merges two ordered vectors and moves reusable scenes. Identical
  immutable Arc data bypasses redundant comparisons only after primary time/index mapping has
  been checked. New arrays still undergo exact chunk comparisons, including line/area join points.

The visible-range clamp also fixes an existing future-only slice that could exceed resident
storage. Regression tests demonstrate the old failure, and verify empty/reversed/extreme ranges,
session gaps, sparse indicators, hidden series, non-first primary series, all OHLC modes, and
histogram zero rules against a direct reference scan. This fixes the range computation itself;
there is no fallback painter or fixture-specific shortcut.

Isolated time lookups remain binary searches. No duplicate SoA store, index cache, approximation,
LOD, GPU projection change, or change-range journal was introduced.

## Application measurement

Both variants run the actual standalone `gfx_components` FinancialChart example and its shared
market fixture, native window, axes, OHLC candles, moving-average line, retained scene, and ordinary
512-bar symmetric lazy-loading buffer. The logical history has 100,000 bars; it is not all resident.
The window is 1488 × 900 logical / 2976 × 1800 physical pixels. Bar spacing 2 exercises a dense view;
spacing 7 guards ordinary use. Resident/visible counts for every run are in the raw result file.

There are ten workloads, three runs per variant and workload, alternating baseline/candidate order.
The physical pointer is parked outside every test window before launch, and the synthetic pointer
is moved outside the chart after startup has become idle, so native startup hover does
not alter the title/crosshair between variants. Each process executes 200 deterministic commands;
the first 20 are warm-up, leaving 540 measured steps per variant/workload. No build, test, or second benchmark runs concurrently. Metal validation
is disabled during measurement and enabled for rendering verification; Rayon and Tokio use one
worker each.

Workloads: a 0–120-bar triangle pan; triangle zoom factor 1–1.6; deterministic last-candle close
updates using a new primary array and shared unchanged indicator; varying visible crosshair; and
16-bar backward paging that exercises the real synchronous window provider. Auto/manual cases
select the actual chart price-scale mode.

`update` is the elapsed UI command, including construction, validation and synchronous state
listeners. `UI update+prepare` adds the CPU layout/scene-recording durations before drawable
acquisition, excluding the nested refresh/paint timers. It does not include Tileink submission.
`Host step` adds all `render_output` host-call durations attributed to that step. It includes
host layout, recording, rendering and presentation calls, and may include waits. Nested refresh
and paint spans are diagnostic only and are **not** added again. These are host elapsed times,
not GPU timestamps, CPU utilization, presented-frame intervals, or measured FPS.

## Results

Times are milliseconds; negative changes mean less time. Quantiles pool all 540 measured steps.
The full host call is reported as a mean because drawable/presentation waits produce a bimodal
distribution; its pooled median can jump between modes without a change in average frame cost.
Individual trial samples, means, P50/P95/P99, frame-call counts and source/binary hashes are in
[the raw report](../benchmarks/financial-chart-cache-metal-2026-10-12.json).

| Workload | Spacing | Update P50, before → after | Change | UI update+prepare P50, before → after | Change | Host step mean, before → after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Manual-domain pan | 2 | 0.229 → 0.228 | -0.5% | 0.390 → 0.387 | -0.7% | 8.080 → 8.035 |
| Auto-domain pan | 2 | 0.324 → 0.297 | -8.4% | 0.477 → 0.451 | -5.4% | 8.070 → 8.149 |
| Auto-domain zoom | 2 | 0.258 → 0.233 | -9.5% | 0.698 → 0.662 | -5.1% | 8.046 → 8.069 |
| Quote, manual domain | 2 | 0.316 → 0.284 | -10.1% | 0.945 → 0.913 | -3.4% | 8.014 → 8.131 |
| Quote, auto domain | 2 | 0.424 → 0.359 | -15.4% | 1.092 → 1.022 | -6.4% | 8.009 → 8.017 |
| Crosshair | 2 | 0.034 → 0.034 | +0.7% | 0.405 → 0.395 | -2.3% | 7.959 → 7.960 |
| History paging | 2 | 0.186 → 0.184 | -1.3% | 0.331 → 0.326 | -1.6% | 8.069 → 8.092 |
| Auto-domain pan | 7 | 0.312 → 0.290 | -7.0% | 0.492 → 0.468 | -4.9% | 8.032 → 8.021 |
| Quote, manual domain | 7 | 0.294 → 0.284 | -3.4% | 0.947 → 0.943 | -0.4% | 8.077 → 7.984 |
| Crosshair | 7 | 0.033 → 0.036 | +8.9% | 0.407 → 0.412 | +1.2% | 7.936 → 7.936 |

The shared renderer and timing instrumentation are identical in both variants. Existing gfx_ui
references to removed Tileink aliases/statistics were reconciled in both copies before building;
the API reconciliation and existing lint cleanups are excluded from the optimization comparison.
Dense-view update P50 improves 8.4% for automatic-domain pan, 9.5% for zoom, 10.1% for
manual-domain quotes, and 15.4% for automatic-domain quotes. Including CPU layout/record, their
P50 reductions are 3.4%–6.4%. Mean UI update+prepare time is lower in all ten measured workloads;
this does not imply that every submetric improves. For example, default-density crosshair command
P50 is about 3 µs higher, its trial-level mean changes alternate signs, and mean update+prepare is
lower. Microsecond-level differences and noisy host-frame tails are not universal wins.
Full host means stay around 8 ms (changes −1.1% to +1.5%), dominated by drawable/presentation
waiting. These runs do not establish higher presented FPS. No hardware cache-miss counters were
collected: timings measure the combined benefit of less traversal, searching and allocation.

Two diagnostic passes allowed native hover to choose different samples: synthetic pointer exit
alone did not isolate real mouse events. Their pixel comparisons failed and those timings were
excluded. Runtime-state logs confirmed equal data/viewport but different crosshair samples.
Parking the physical pointer fixed the comparison; final non-crosshair cases assert no inspection.
All reported timings use the physically fixed-input run.

Changing the automatic Y domain still invalidates retained geometry; reducing GPU candle/path
work is a separate optimization.

## Verification and artifacts

All 185 focused release chart tests, 1,707 broader gfx_ui/gfx_components release tests, physical
Metal title pixel regression, formatting, and all-target release Clippy with `-D warnings` pass. All tests run
single-threaded. All seven SVG categories pass; all 1,712 output hashes equal the previous verified
output. The 30 matched application capture pairs have exactly equal decoded RGBA pixels and
representative native chart captures were visually inspected.

Local raw logs, captures, samples, manifest and frozen binaries are under
`/Users/jian/tileink/target/chart-cache/`. Temporary probes and modified benchmark examples were
confined to disposable copies and removed after the measurement. Production sources contain no
timers, benchmark commands, or benchmark-only public API.


## Optional sparse liquidity layer

`FinancialChartModel::liquidity(&State<LiquidityOverlay>)` binds immutable, validated UTC/price
cells and current-depth bars. The component projects and clips geometry inside its existing
price plot; it owns no order-book algorithm, source connection or second price axis. Empty or
unknown quantities are absent. The depth profile is embedded immediately left of the Y axis.
A separate retained layer (6) paints between the grid and candles. Its key is projection, overlay
identity and the actual candle time grid; changing OHLC or crosshair alone does not rebuild it.
Other cached layers do not retain liquidity collections. Optional data defaults to empty, not
synthetic values. Limits are 16,384 cells, 10,000 bars and 400 authored profile pixels (clamped to
30% of the plot width). This is a new source-independent chart capability.

## Visible chunk submission

Retained series reconcile immutable data and absolute chunks across the entire bounded resident
window, but submit only chunks whose horizontal ink bounds intersect the current plot. A clip
alone does not remove CPU recording/copying or GPU submission work for fully offscreen geometry;
this fixes that redundant work at the chart layer boundary, for every renderer backend.

The conservative intersection includes the preceding line/area join, candle and histogram widths,
series stroke width, and physical-pixel alignment outsets. Empty plots submit no series chunks.
Panning evaluates current projected coordinates, including the retained pan translation. It does
not reload history, recalculate indicators, alter automatic price fitting, or change object ordering.
Chunk painter identities and their data remain resident; a Canvas cache for a culled layer may be
released and recorded again when it returns to view. Resize, zoom and data corrections retain the
existing geometry and data invalidation rules.

Regression tests cover offscreen submission, painter reuse during panning, fractional chunk-edge
joins, wide strokes and empty plots. The explicit native GPU pixel test compares culled and full
resident painting for candles, lines, areas and histograms across fractional views, negative absolute
indices and multiple DPI scales. This guards rendered pixels, not only culling counts.
