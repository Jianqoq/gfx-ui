# Explicit reactive notification batches

`gfx_ui::var::batch` makes related state writes one notification boundary. Sources update
immediately; derived bindings settle in dependency order before observers and element invalidations
are delivered. `Derived::computed` / `DerivedCell::computed` declare every input and share one
computation across them; `_eq` variants stop unchanged outputs. Separate `bind_*` callbacks retain
their independent meanings. Outside a batch, the persistent synchronous dispatch path remains.
This fixes dependency-diamond intermediate publication at the scheduling boundary, rather than
hiding it with additional frames. Source values are not rolled back on panic.
See [state semantics](state-layout-theme.md#binding-patterns) for the API and reentrancy contract.

The state module is split by ownership: values, derivations, property subscriptions, watcher
registrations, and the batch scheduler. A non-generic notification node can be queued without
requiring ordinary borrowed state values to become `static`. Callbacks and retired captures run
outside registry and scheduler borrows. Cycles are rejected before a binding is installed.

DataGrid retains the actual remapped selection until its observer consumes it. The previous scoped
flag expired before deferred delivery, causing an external row move to scroll the viewport. A
regression test reproduces that jump and also verifies that the next user selection still navigates.

## Native application measurement

The actual 20,000-row, 32-column DataGrid runs on Apple M5 Metal at 980 × 650 logical points
(1960 × 1300 pixels). Identical probes compare the preceding committed runtime, the new runtime
without a batch, and the new runtime with one explicit batch around individual row replacements.
Each run warms 20 updates, then records 120 updates. One-row baseline and unbatched variants have
seven interleaved trials; the other variants have three. All 26 final PNGs match for their workload.
Probes have been removed from production source.

| Row replacements | Variant | P50 update + prepare, ms | Mean update + host frame, ms |
| --- | --- | ---: | ---: |
| 1 | preceding runtime | 0.381 | 7.878 |
| 1 | new, synchronous | 0.438 | 7.927 |
| 1 | new, explicit batch | 0.461 | 7.847 |
| 24 | preceding runtime | 1.105 | 7.949 |
| 24 | new, synchronous | 1.107 | 7.939 |
| 24 | new, explicit batch | 1.116 | 7.941 |

This workload does **not** demonstrate a meaningful frame-time speedup. The ordinary path's mean
host frame changes +0.6% (one row) and −0.1% (24 rows). The 24-row prepare workload stays within 1%.
Single-row preparation varies substantially between runs: trial P50 ranges are 0.267–0.519 ms
before and 0.262–0.533 ms afterward; the pooled P50 rises 0.057 ms and cannot be called a gain.
These are elapsed host scopes, including configuration joins, rather than CPU utilization or GPU
timestamps. Their sum must not be interpreted as FPS or pure shader speed.

Sparse collection notifications are already cheap, and final layout/paint preparation still has
to bind every changed visible row. Batching mainly provides coherent multi-source state and removes
repeated notification work when an application actually has that work. Semantic tests verify the
recomputation counts; those counts are not substituted for application performance measurements.
The [raw report](../benchmarks/reactive-batch-metal-2026-10-13.json) preserves every sample and binary
hash, including the noisy single-row runs.

Validation: 974 component and 757 UI core release tests pass with one test thread, plus integration
and documentation tests. All-target release Clippy denies warnings. Native DataGrid scenarios pass
under Metal validation in fixed, precomputed, and measured modes. All 1,712 SVG output hashes are
unchanged, and all Metal renderer examples build.
