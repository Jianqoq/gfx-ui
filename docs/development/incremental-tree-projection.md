# Incremental VirtualTreeView projection

VirtualTreeView now keeps a keyed contiguous projection. Expansion edits replace only the branch
and its visible descendants; guide changes update only affected descendant columns. Invisible
node state changes publish nothing, and their latest retained values are read when revealed.
Other rows retain their content tokens. Shifted resident rows still rebind because the logical
index is a public binder input. Absolute row top/height is computed at binding and reveal time,
so shifting a suffix never clones or rewrites all of its geometry.

`KeyedList::splice` validates and replaces a contiguous range in one O(n + k) operation: suffix
storage/positions move once rather than once per inserted or removed row. Outside tokens survive;
replacement rows get fresh lifetimes. A tree expansion still has O(n) suffix movement and key
index maintenance in the worst case; this change does not claim O(k) total structural cost.
Guide updates cost O(k), and hidden changes require only their visibility lookup. Full source
replacement still validates IDs and rebuilds projection/watches. Leaf guide cells have no semantic
effect and need no watcher.

`items(...)` returns Result to reject duplicate IDs throughout the tree, including collapsed
descendants. Invalid later `State<Vec<TreeNode<T>>>` replacements retain the accepted rows and
enter an explicit frame failure state; subsequent valid sources recover. A valid empty source
still publishes an empty tree. Callers use `items(...)?.bind_row(...)`.
One projection owner serializes source replacement and incremental node edits. It subscribes
before initial publication so synchronous row observers cannot lose a replacement source.
Callbacks use source-binding identity and watcher generations to retire notifications already
captured by an in-flight dispatch. Focus follows stable IDs across source replacement and
collapses to the nearest visible ancestor. These are permanent model/lifecycle fixes.

`row_height` rejects nonfinite, subpixel, or unrepresentable aggregate extents before changing
configuration. `reveal_node` returns `Result<bool>`: errors preserve rejected source/geometry
failures, while `false` means no live view, target, or usable viewport. Controllers retain their
projection owner weakly, so an external controller cannot keep a removed view's failure active.

Native keyboard regression first reproduced `RefCell already borrowed`: the old keyboard handler
held the projection borrow while expansion synchronously replaced it. Commands now resolve under
short borrows and release them before execution. The example retains arrow/Enter collapse/expand,
far-node reveal, bounded pooling, and resize regression scenarios.

## Real application measurement

Measured 2026-10-13, Apple M5, release, native Metal. The actual new standalone explorer application
renders 200 folders × 100 files (20,200 nodes), using the same row/style/source in both versions.
Baseline uses projection code from commit `0f2d733f`. Window size is 920 × 700 logical /
1840 × 1400 physical pixels. Three alternating-order trials each perform 140 updates, discard
20 warmups, and retain 360 samples per variant/case. No tests/builds run concurrently; Metal
validation is disabled, Rayon and Tokio use one worker. Temporary timing hooks are removed.

Guide changes exercise metadata binding but this example does not paint vertical guides, so that
case does not measure the cost of an application-specific guide painter. Hidden changes toggle a
leaf inside a collapsed branch. Visible/offscreen cases toggle folders 0/100 respectively.

| Change | Update+prepare P50, ms | P95, ms | Host step mean, ms | Host step P95, ms |
| --- | ---: | ---: | ---: | ---: |
| visible | 2.049 → 1.947 | 2.427 → 2.465 | 8.137 → 7.890 | 9.051 → 8.803 |
| offscreen | 2.248 → 0.776 | 2.666 → 1.025 | 8.119 → 7.868 | 9.045 → 8.605 |
| guide | 2.236 → 1.193 | 2.650 → 1.377 | 8.122 → 7.824 | 9.053 → 8.850 |
| hidden | 2.244 → 0.129 | 2.665 → 0.201 | 8.124 → 7.913 | 9.009 → 8.932 |

Preparation includes configuration join waits. Host step adds the separate model-update duration
to complete render host calls, including display/drawable waits. A shorter synchronous update
leaves more time waiting inside render, so render alone increases in some cases while the full
step decreases. Update+prepare P50 improves 5.0–94.2%; full-step mean improves 2.6–3.7%.
These measurements do not establish GPU execution time, CPU utilization or a presented FPS gain.

All 12 baseline/candidate capture pairs are byte-identical, and all 1,712 SVG hashes are unchanged.
Focused and full relevant single-thread release tests, all-target strict release Clippy, and
native input/scroll/reveal/resize automation under Metal validation pass. Tests compare nested,
batched edits with full flattening and cover focus identity, retained hidden state, selective
binding, current geometry, invalid sources, queued callbacks and atomic collection journals.

[Raw samples and summaries](../benchmarks/incremental-tree-metal-2026-10-13.json) retain binary
and screenshot hashes and every trial. Local evidence is under
`/Users/jian/tileink/target/gfx-features/tree/`.
