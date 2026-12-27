# Taffy 0.15 layout comparison — 2026-10-25

Grid benefits substantially in these fixtures. Single-leaf updates also improve, especially in
nested Flex. Ordinary Flex viewport resizing is slightly slower. This is a layout-phase comparison;
it does not measure App FPS or total frame time.

## Method

- Windows build 26200, AMD Ryzen 9 9950X3D (16 cores / 32 logical processors).
- Both versions use Rust 1.98.0-nightly (14210df0e, 2026-05-31), x86_64 MSVC, the release profile
  and the same `vulkan` feature. This is gfx_ui's configured compiler; App acceptance is checked
  separately with its configured compiler.
- Nine paired process runs, alternating AB/BA order after one discarded warmup per executable.
  Each process uses CPU affinity mask 4 and AboveNormal priority. No builds run during measurement.
- The same temporary measurement code exercised `BuildContext::compute_layout`, with Taffy rounding
  disabled exactly as in native windows. The renderer's pixel alignment is unchanged. Tree building,
  widget traversal/finalization, painting, GPU work and font-database startup are excluded.
- Each run records eleven batch samples per mode. Resize and single-leaf update batches contain
  32 operations; unchanged cached batches contain 8192. Resize alternates 1280/1440px at 1080px high.
  Single-leaf samples include one style admission and ancestor invalidation before layout.
- All measured node location/size checksums at both viewports match across versions in every pair.
  These synthetic fixtures use the framework's real layout and intrinsic text measurement path;
  they are not complete trading-app frames. The 1000-row cases are stress cases, not visible-row
  counts from virtualized widgets.

Baseline is gfx_ui `eea18703` with Taffy 0.14.0 plus the identical measurement harness. Candidate is
the 0.15.0 migration with explicit Relative widget defaults. Default/inset and nested absolute
percentage regressions passed on 0.14, failed on the uncorrected 0.15 default, then passed with the
framework positioning contract restored. Container alignments use direct NORMAL values; optional
self alignment retains the distinct auto state. These are semantic API changes, not timing hacks.

The upgrade also exposed a headless test-context mismatch: it still enabled Taffy rounding,
while native windows disable it. A fractional-size regression reproduced that mismatch before
the helper was aligned with native configuration. Button/viewport assertions now compare exact
fractional geometry instead of adding round/floor assumptions. App Close/toolbar assertions remain
unchanged; their bottom divider borders receive matching top padding to center controls in the full
outer row. The benchmark explicitly disabled Taffy rounding in both measured executables from the
start, so this test-context correction does not change the recorded comparison.

## Results

Times below are medians of nine per-run medians, in microseconds. Change is the ratio of the two
displayed medians; negative means less time.

### Viewport resize

| Fixture | Nodes | 0.14 µs | 0.15 µs | Time change |
|---|---:|---:|---:|---:|
| flex_table_100 | 901 | 136.80 | 139.03 | +1.6% |
| flex_table_1000 | 9001 | 1384.15 | 1396.28 | +0.9% |
| grid_100 | 801 | 418.32 | 246.53 | -41.1% |
| grid_1000 | 8001 | 4126.76 | 2339.75 | -43.3% |
| nested_flex | 1366 | 233.78 | 243.05 | +4.0% |
| text_form_100 | 401 | 77.36 | 80.20 | +3.7% |

### Single-leaf style update

| Fixture | Nodes | 0.14 µs | 0.15 µs | Time change |
|---|---:|---:|---:|---:|
| flex_table_100 | 901 | 11.13 | 10.53 | -5.4% |
| flex_table_1000 | 9001 | 86.15 | 80.48 | -6.6% |
| grid_100 | 801 | 401.44 | 230.80 | -42.5% |
| grid_1000 | 8001 | 3992.90 | 2118.32 | -46.9% |
| nested_flex | 1366 | 725.89 | 91.97 | -87.3% |
| text_form_100 | 401 | 10.08 | 9.59 | -4.8% |

### Unchanged cached layout

| Fixture | Nodes | 0.14 µs | 0.15 µs | Time change |
|---|---:|---:|---:|---:|
| flex_table_100 | 901 | 0.0200 | 0.0248 | +23.9% |
| flex_table_1000 | 9001 | 0.0201 | 0.0246 | +22.4% |
| grid_100 | 801 | 0.0204 | 0.0249 | +21.8% |
| grid_1000 | 8001 | 0.0204 | 0.0251 | +23.1% |
| nested_flex | 1366 | 0.0200 | 0.0250 | +25.0% |
| text_form_100 | 401 | 0.0199 | 0.0254 | +27.2% |

Cached calls grow from about 20ns to 25ns: the relative percentage is large because the baseline
is tiny; the absolute difference is about 5ns per call. Flex resize changes are small but the larger
and text fixtures show a repeatable increase. A workload dominated by Grid or dirty nested Flex
can benefit much more than a mostly cached Flex UI. Ordinary Flex resize has no measured gain here.

## Historical record

This report retains the completed comparison. The temporary benchmark, synthetic fixtures,
comparison scripts, raw measurement files and local diagnostic artifacts were removed after
measurement. No benchmark remains registered in the test suite.

The upstream [0.15 release notes](https://github.com/DioxusLabs/taffy/releases/tag/v0.15.0) describe
the alignment/positioning changes and layout optimizations. Their percentages use other workloads;
the measurements above are the evidence for this framework.

## Acceptance checks

- Release tests: 1053 gfx_ui unit tests, 1355 gfx_components unit tests, three integration tests and
  two documentation tests passed. One existing component test is ignored by the normal suite. Native
  Vulkan tests used a process-local Khronos validation layer.
- The dependent App passed 1655 App tests and 17 component tests with its configured Rust 1.99.0
  compiler. Both workspaces passed formatting and strict all-target release Clippy.
- A release App build passed native Appearance preset, Settings and shared backtest configuration
  automation in both light and dark themes. The configuration scenario imported the real Local
  History DLL into disposable capture storage. Modal categories, dropdown selection, cancellation,
  short-window containment and chart/ticket alignment passed without changing scenario assertions.
