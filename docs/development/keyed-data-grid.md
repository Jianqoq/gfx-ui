# Incremental keyed DataGrid

Measured on 2026-10-13, Apple M5, native Metal, release builds. The actual standalone DataGrid
application renders 20,000 rows × 32 columns at a 980 × 650 logical window size (1960 × 1300
physical pixels on this Retina display),
with two frozen columns and pooled horizontal/vertical cells. Both variants use the same binary,
renderer, scene, style, and deterministic data. The legacy variant submits a State<Vec<T>> update;
the keyed variant submits the same changed rows through KeyedList. This measures the interface
and component path together, not a standalone collection microbenchmark.

Five workloads run under fixed and precomputed variable row heights: one visible quote without
sorting; one visible quote with an unchanged Symbol sort key; one offscreen quote under Symbol
sorting; one changed Quantity sort key; and 256-row quote batches under Symbol sorting. Each
variant performs 140 updates, discards 20 warm-up steps, and repeats three times in alternating
order (360 measured samples per variant/workload). The physical pointer is parked at desktop
(1, 1), and synthetic input moves outside the app before startup settles. Each update is followed
by an ordinary frame request. No tests, builds, or other benchmarks run during measurement;
Metal validation is disabled and Rayon/Tokio use one worker.

CPU update+prepare adds the synchronous model mutation/observers to all layout/scene-recording
attempts attributed to that step, stopping before presentation. Host step adds the model update
to all render_output host-call durations; it includes drawable/display waits and may contain more
than one frame attempt. These timings do not measure GPU execution, cache misses, or presented
FPS. Temporary measurement code was removed after the run.

| Row heights | Workload | CPU update+prepare P50, ms | Change | Host step mean, ms |
| --- | --- | ---: | ---: | ---: |
| fixed | unsorted | 1.127 → 0.328 | -70.9% | 7.957 → 7.956 |
| fixed | visible | 1.201 → 0.376 | -68.7% | 7.909 → 7.828 |
| fixed | offscreen | 1.193 → 0.415 | -65.2% | 7.924 → 7.830 |
| fixed | sort-key | 1.963 → 0.280 | -85.8% | 7.980 → 7.947 |
| fixed | dense | 1.188 → 0.382 | -67.8% | 7.929 → 7.992 |
| precomputed | unsorted | 1.176 → 0.483 | -58.9% | 7.930 → 7.853 |
| precomputed | visible | 1.263 → 0.463 | -63.3% | 8.174 → 7.826 |
| precomputed | offscreen | 1.204 → 0.381 | -68.3% | 7.915 → 7.852 |
| precomputed | sort-key | 2.081 → 0.420 | -79.8% | 8.148 → 7.870 |
| precomputed | dense | 1.276 → 0.512 | -59.9% | 7.931 → 7.881 |

CPU update+prepare P50 falls 58.9–85.8% across these workloads. Mean host step changes between
−4.3% and +0.8%, remaining about 8 ms because presentation waiting dominates.
At the measured commit, the precomputed-height path still resolved all logical row heights after
a source update, so that remaining work is deliberately visible here. The later
[incremental row-height change](incremental-row-heights.md) measures removing that pass separately. Dense or structural mutation costs
must not be inferred from the one-row results.

All 30 baseline/candidate PNG pairs are byte-for-byte equal; all 1,712 SVG output hashes match
the prior verified renderer. Semantic tests cover atomic validation, contiguous journals under
reentry, nested index projections, sparse resident binding, explicit invalidation, exact sorting,
and stable selection/editor targets. The full samples and summary are stored in
[the raw report](../benchmarks/keyed-data-grid-metal-2026-10-13.json). Local captures and logs live
under /Users/jian/tileink/target/gfx-features/keyed/.

The earlier diagnostic run at 980 × 650 physical pixels clipped the application and is excluded.
An editor follows its keyed row while resident; an external move offscreen closes it without
scrolling the viewport or placing its draft over another pooled row.

The example and resize regression now request logical window sizes explicitly, matching the
logical grid dimensions on both standard and Retina displays. Physical sizes had clipped the
grid and made the centered-resize pixel test exercise a different, constrained text layout.

Validation: focused and broader single-thread release tests, all-target release Clippy with
warnings denied, and the complete native DataGrid automation under Metal validation in fixed,
precomputed and measured height modes. The native resize, edited-row navigation, cell-selection
pixel checks, column-width anchoring and forward/reverse reorder scenarios all pass. Drag checks
choose complete targets from the actual viewport and accept continuous animation progress between
native events; they still verify non-snapping motion and the final landing geometry.
