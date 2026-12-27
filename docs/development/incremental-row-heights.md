# Incremental virtual row heights

Keyed VirtualList and DataGrid now reconcile height dependencies rather than invalidating the
entire extent index after every content notification. This removes the source of the repeated
height pass and measured-row reset; it is a permanent component algorithm, not a measurement
shortcut. Fixed-height lists do not create a height source or subscribe to its journal.

A typed VirtualList height resolver depends on the row and its logical index. An unchanged stable
row reuses its height only when both inputs remain unchanged. DataGrid's resolver depends on its
source item, so sorting remaps cached source heights without invoking application callbacks.
Complete source tokens remain significant, including nested projection indices. General untyped
`item_height_by(Fn(usize))` closures keep full invalidation because their dependencies cannot be
inferred. Row-local callbacks must be pure; captured presentation inputs use `watch_invalidate`
or `invalidate_rows` for explicit full invalidation.

Precomputed heights use contiguous source storage and a dense subtree-sum index. A k-row sparse
update resolves the final changed rows and updates sums in O(k log n); dense replacement and
permutation rebuilds use O(n). Offset/range queries are O(log n), and total extent is O(1).
Measured rows keep sparse source-identity corrections across unrelated updates and grid sorting;
content replacement invalidates only that row. Generic indexed binders also invalidate moved
inputs. Width and presentation epochs still clear measurements and preserve the viewport anchor.
Structural source changes reconcile identities rather than assuming positions identify content.

Both dense and sparse extent indices recompute actual child sums on replacement. The previous
accumulated-delta index permanently lost small neighboring heights after a huge valid f32 row
shrank; regression tests reproduce and fix that numerical failure. Height validation commits
atomically, with invalid totals leaving both metadata and index available for retry.

## Application measurement

Measured on 2026-10-13 on Apple M5, native Metal, release builds. Baseline is gfx_ui commit
`c35b98e6`; the candidate adds this change. Both run the real standalone DataGrid application:
20,000 keyed rows × 32 columns, two frozen columns, 980 × 650 logical / 1960 × 1300 physical
pixels. Fixed, precomputed and measured modes each exercise visible price replacement, a visible
status/height change, offscreen replacement, changing a Quantity sort key, and 256 distributed
row replacements. Symbol sorting remains active in the other cases.

Each variant runs 140 updates per case, discards 20 warmups, and repeats three times in alternating
order, giving 360 retained samples per variant/case. Rayon and Tokio use one worker; Metal
validation is off. The physical pointer is parked at (1, 1), synthetic input stays outside the
window, and no builds or tests run concurrently. Temporary instrumentation is removed afterward.

Update+prepare sums model mutation/observers and renderer preparation before presentation.
These are elapsed host scopes, including configuration join waits, not CPU utilization or GPU
execution. Host render includes drawable/display waits; neither metric measures presented FPS.

| Heights | Case | Update+prepare P50, ms | P95, ms | Host render mean, ms |
| --- | --- | ---: | ---: | ---: |
| fixed | visible | 0.431 → 0.357 | 0.838 → 0.844 | 8.040 → 7.946 |
| fixed | height | 0.287 → 0.292 | 0.806 → 0.813 | 7.844 → 7.926 |
| fixed | offscreen | 0.253 → 0.329 | 0.620 → 0.635 | 7.950 → 7.835 |
| fixed | sort-key | 0.369 → 0.397 | 0.765 → 0.843 | 7.724 → 7.727 |
| fixed | dense | 0.377 → 0.354 | 0.977 → 0.971 | 7.766 → 7.797 |
| precomputed | visible | 0.395 → 0.335 | 1.051 → 0.846 | 7.921 → 7.883 |
| precomputed | height | 0.472 → 0.401 | 1.267 → 0.970 | 8.065 → 7.961 |
| precomputed | offscreen | 0.358 → 0.290 | 0.860 → 0.649 | 7.871 → 7.825 |
| precomputed | sort-key | 0.465 → 0.414 | 1.400 → 1.194 | 7.884 → 8.195 |
| precomputed | dense | 0.536 → 0.511 | 0.846 → 1.250 | 7.776 → 7.790 |
| measured | visible | 0.968 → 0.410 | 1.209 → 0.859 | 8.109 → 8.168 |
| measured | height | 0.965 → 0.380 | 1.218 → 0.680 | 7.935 → 7.854 |
| measured | offscreen | 0.935 → 0.196 | 1.171 → 0.347 | 7.932 → 7.863 |
| measured | sort-key | 1.029 → 0.315 | 1.224 → 0.551 | 7.855 → 7.773 |
| measured | dense | 1.080 → 0.459 | 1.258 → 0.828 | 7.889 → 7.887 |

Measured-height update+prepare P50 falls 57.7–79.0%; precomputed-height P50 falls 4.6–18.9%.
Fixed-height control results vary in both directions and receive no algorithmic speedup. Mean
host render remains near 8 ms. The initial precomputed sort-key mean rises 3.95%, and the dense
case has a larger preparation P95 despite its smaller median; three additional alternating-order trials cover each case. In that follow-up, sort-key host mean
is 7.797 → 7.840 ms (+0.56%) and P95 is 15.055 → 14.982 ms. Dense host mean is
8.126 → 7.768 ms; preparation P95 is 1.215 → 1.218 ms. The original larger host/tail increase
is not repeatable. Sort-only remapping remains O(n) and its preparation timings vary in both
directions; it has no guaranteed speedup. All original and follow-up samples remain in the report.

All 51 baseline/candidate PNG pairs (45 primary and six follow-up) are byte-for-byte equal. All 1,712 SVG output hashes remain
unchanged. Focused and broader single-thread release tests, strict all-target release Clippy,
and native DataGrid/VirtualList automation in all three height modes pass. Coverage includes
sparse updates, source moves/insertion/removal, nested projections, exact range boundaries,
measurement reuse, width invalidation, scroll anchoring, and atomic error recovery.

[Raw samples and summaries](../benchmarks/incremental-row-heights-metal-2026-10-13.json) include
per-trial results, binaries' SHA-256 identities, and capture hashes. Local captures and diagnostic
runs are under `/Users/jian/tileink/target/gfx-features/heights/`.
