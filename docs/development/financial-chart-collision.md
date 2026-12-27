# FinancialChart collision indexing

This replaces the drawing/mark pointer path's linear source scan and repeated geometry building.
The change fixes the algorithm at the component owner; it is not a hit tolerance or frame-rate
workaround. Painting and precise hits still use one authored geometry builder.

## Ownership and query semantics

Each installed chart model owns a `CollisionModel`. Replacing/unmounting that model retires its
cache with the binding. Shape and execution-mark sources have separate indexes. Source publication
revisions are read synchronously, including inside notification batches; observer delivery order
cannot authorize stale hits. Unpublished mutation through raw state storage is outside this contract.

- A packed median BVH indexes primitive bounds. Curves/ellipses group nearby segments to bound
  tree size. Shape identity lookup and selected-handle tests do not scan the drawing vector.
- Selected handles keep priority, including over frontmost bodies. Branches record their maximum
  document order and visit higher orders first; a proven hit prunes lower orders. Multiple leaves
  of one shape are deduplicated with reusable query stamps. Equal/overlapping geometry still picks
  the last document row. Locked geometry remains selectable but exposes no handles.
- Volume Profile has four border primitives (plus handles when selected). Histogram bins, fills
  and full rectangle interiors are never collision targets. A 1,000-bin profile does not create
  1,000 hit objects. Visible-range profiles create no drawing collision object.
- Narrow-phase geometry is built only for candidates and cached for the current projection.
  Text and arrowheads use conservative **screen-pixel** padding during the broad phase, then the
  same exact segment/label tests as painting. Stroke style changes do not widen the interaction
  tolerance or invalidate unchanged geometry.
- One authored geometry edit refits affected leaves and locally rotates branches. If accumulated
  branch-perimeter cost exceeds 1.5 times the last build cost, only cached bounds are bulk-balanced.
  This maintenance threshold affects performance, never hit semantics. Insert/delete/reorder or
  primitive-count changes rebuild the tree.

## Moving cameras and lazy data

The BVH has its own reference projection and a buffered coverage extent. Pointer/tolerance bounds
are mapped directly from current screen coordinates into that reference. Ordinary pan/zoom/resize
inside coverage does not rebuild every drawing. Extended rays and axis lines are prepared against
coverage; leaving it rebases. Numerically unrepresentable mappings rebase or return the original
geometry error, never fabricate anchors. Projected zero-area
rectangles/profiles and near-degenerate parallel channels rebase across camera changes because
their existing geometry has screen-space epsilon branches.

Coordinate mapping must not round-trip pointer pixels through a market price or a global bar index:
a narrow domain around a large floating-point value can quantize a pointer by many pixels. Direct
affine mapping and outward broad-phase rounding retain pixel precision. Precise hits keep their
original coordinates and tolerance.

Only a published source change compares resident time grids/prices. Unchanged pointer queries do
not scan bars or drawings. Lazy prepend/append/eviction checks **all overlapping UTC values at the
same absolute logical indices**, not just generation/endpoints/length. Anchors wholly inside an
unchanged overlap keep geometry; newly admitted, evicted or extrapolated anchors rebuild. A changed
interior session gap, nominal interval or unmatched grid rebases. Resident close revisions invalidate
only Regression Trend drawings whose authored range intersects the changed range. Cache comparison
is O(resident bars + published shapes), bounded by the current loaded window, once per publication.

Execution marks use resident containing-bar lookup, not shape timestamp interpolation through
session gaps. A changed resident grid rebuilds their point mapping; camera motion queries the same
reference-space BVH. No shape/mark collision operation requests history or retains a five-year
candle array. The cache holds authored primitive bounds, at most one precise geometry per shape,
and one shared immutable prior resident snapshot for comparison.

This is a spatial pruning algorithm, not a constant-time worst-case guarantee. Many genuinely
intersecting non-hitting primitives or very large labels can require many candidates. The old full
scan remains test-only as a semantics oracle, never a runtime alternate path.

## Verification

Initial index construction/rebasing is synchronous and scales with authored primitive count.

Release semantic tests cover all drawing kinds against the oracle across camera/layout changes,
selected handles, coincidence, many independent refits, label precision, lazy window changes,
interior grid/interval changes, projected degeneracy/rebase, synchronous batches, live close revisions, empty/deleted sources,
execution session gaps and recovery after failed geometry. Structural work-count assertions avoid
flaky timing thresholds in ordinary CI.

Host-painted histogram ink can participate through `on_plot_interaction`: applications own their
statistics and can provide a separate profile-level index plus bucket lookup. Histogram bins still
never enter the native shape BVH. This hook selects ink without taking over native edge/handle,
execution-mark priority or the chart's ordinary pan capture. Coordinates are logical plot coordinates
and hosts must invalidate their mapping when resident UTC/index geometry changes.
