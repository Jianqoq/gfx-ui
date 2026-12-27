# GFX UI Components

This context defines the public product language used by reusable GFX UI components. It keeps
component APIs independent from gallery examples and application-specific trading infrastructure.

## Dynamic component mounting

**Dynamic Mounting**:
Imperative runtime insertion, replacement, movement, or removal of heterogeneous Widget instances
without rebuilding unrelated parents or siblings. It does not imply a declarative virtual tree,
keyed reconciliation, or React state preservation.
_Avoid_: React reconciliation, dynamic visibility

**Dynamic Child ID**:
An opaque stable handle reserved when insertion or replacement is submitted and made live only by
a successful structural commit. It addresses a mounted child independently of sibling indices and
remains stable across sibling reorder. Rejection, removal, or replacement invalidates the handle;
replacement reserves a distinct Dynamic Child ID, which becomes live only on commit.
_Avoid_: Child index, global Element ID, reconciliation key

**Dynamic Slot**:
An ordinary static Widget that owns one real Element/Taffy root participating in layout, visibility,
transform, and hit ancestry plus zero or one runtime-replaceable heterogeneous child, optimized for
page or region replacement. It shares the Dynamic Mutation, Dynamic Child ID, and Dynamic Mutation
Ticket engine with Dynamic Children, permits an internally static child subtree, may directly replace
an existing region container without an extra wrapper, and provides no hostless/display-contents mode.
_Avoid_: raw `Vec<Box<dyn ...>>` mutation, hostless dynamic children, transparent dynamic host

**Dynamic Children**:
An ordinary static Widget that owns one real Element/Taffy root participating in layout, visibility,
transform, and hit ancestry plus an ordered collection of zero or more heterogeneous runtime children
with insert, move, replace, remove, and clear operations. It shares the Dynamic Mutation, Dynamic
Child ID, and Dynamic Mutation Ticket engine with Dynamic Slot, permits internally static child
subtrees, may directly replace an existing region container without an extra wrapper, and provides no
hostless/display-contents mode.
_Avoid_: raw `Vec<Box<dyn ...>>` mutation, hostless dynamic children, transparent dynamic host

**Dynamic Host Handle**:
A cloneable UI-thread-local submission handle shared by Dynamic Slot and Dynamic Children for
queuing Dynamic Mutations; it is neither Send nor Sync and does not require Widgets or factories to
be Send. Worker or async threads pass data through the existing waking application message/event
proxy, while widget construction and mutation submission occur on the owning UI thread.
_Avoid_: cross-thread Widget transfer, Send-bound core Widget API

**Sparse Portal Pass**:
A second root phase that visits only portal-capable or registered ancestor branches and portal
subtrees; a runtime portal-owner count skips it entirely when zero, dynamic hosts maintain compact
portal-child indices, and portal hit testing uses the same sparsity. Adding a dynamic host must not
cause a second full UI-tree traversal on a portal-free tree.
_Avoid_: full-tree portal traversal, conservative always-on portal scan

**Dynamic Mutation**:
An insert, move, replace, or remove request that event, timer, or command callbacks can submit. It
does not mutate the tree during the current traversal; the owning dynamic host applies it in a safe
mutation phase after the current transaction ends and before the next layout/render.
_Avoid_: immediate tree mutation, render-time mutation

**Dynamic Mutation Batch**:
An explicit group of Dynamic Mutations validated and prepared together; structural commit occurs
only after every candidate mount succeeds, so prepare failure leaves the previously committed tree
unchanged. A standalone mutation is a one-operation batch; after commit, retirement and cleanup are
failure-total and report errors without rolling back the commit.
_Avoid_: partial mutation, frame-wide implicit batch

**Dynamic Mutation Ticket**:
A receipt returned when a Dynamic Mutation is queued that may expose reserved Dynamic Child IDs
immediately but resolves only after safe-phase processing. Its outcome distinguishes pre-commit
rejection, which permanently invalidates reservations and leaves the previously committed tree
intact, from a committed outcome, which confirms live IDs. Retirement or cleanup errors attached to
a committed outcome are reported failure-total but do not roll back the committed topology. Ignored
tickets still route errors to application error handling while the host remains mounted or retires
through the standard Widget lifecycle; a host abandoned through bare Rust `Drop` can only log its
pending failures. UI callbacks must not block waiting.
_Avoid_: synchronous mount result, silent mutation failure

## Financial chart

**Financial Chart**:
A reusable chart component that presents financial Series as Candles, Line, or Area and hosts
interactive Chart Shapes and application-supplied Trade Records.
_Avoid_: K-line chart, Trading App chart

**Series**:
An ordered financial data layer rendered as Candles, Line, or Area that participates in painting and
price scaling but is excluded from the chart selection model.
_Avoid_: Shape, selectable layer, plot

**Primary Series**:
The Series that owns title OHLC values, Current Price, and the canonical UTC time slots used to
align other Series; it does not own the viewport's X-scale anchor or displayed Symbol identity.
_Avoid_: Main dataset, active Series

**Symbol Title**:
The application-supplied identity and display metadata shown in the plot's title overlay, independent
from the Primary Series that supplies its market values.
_Avoid_: Primary Series name, dataset title

**OHLC Series**:
A Series of Bars that may use Candles, Line, or Area Presentation Mode.
_Avoid_: Candle Series, price history

**Value Series**:
A Series of UTC-identified scalar values that may use Line or Area Presentation Mode and leaves a
visual gap wherever a Primary Series time slot has no matching value.
_Avoid_: Indicator, overlay

**Bar**:
One UTC-identified OHLC observation. Bars remain equally spaced by logical index even when their
strictly increasing UTC timestamps contain exchange-session gaps.
_Avoid_: Candle, data point

**Presentation Mode**:
The visual projection of a Series as Candles, Line, or Area; Line and Area project each Bar's
close value.
_Avoid_: Series type, chart data type

**Chart Data Window**:
The ordered, currently resident subset of Bars supplied by an application to a Financial Chart.
_Avoid_: Dataset, loaded candles, page

**Visible Range**:
The half-open Bar-index range currently projected into the Financial Chart's plot viewport.
_Avoid_: Loaded range, time range

**Buffer Count**:
The symmetric number of resident Bars retained on each side of the Visible Range before another
Chart Window Request is required.
_Avoid_: Cache size, overscan pixels

**Chart Window Request**:
A typed request emitted when the Visible Range crosses the usable boundary of its Chart Data
Window; the application, not the component, resolves it.
_Avoid_: Fetch, network request, pagination

**Right-Pinned**:
A viewport state in which streaming Bars remain anchored to the latest Bar and may advance the
Visible Range automatically.
_Avoid_: Auto-scroll, live mode

**Future Blank Slot**:
An unoccupied Bar-index position reserved to the right of the latest Bar for visual breathing room.
_Avoid_: Missing Bar, forecast Bar

**Chart Time**:
The unit-bearing `ChartTime` Unix-nanosecond UTC identity used by every Bar, window request,
viewport, and interaction
state; exchange and local time zones are label-only projections.
_Avoid_: Local timestamp, exchange timestamp

**Candle Paint**:
The body, wick, and border colors for one Bar in Candles Presentation Mode, supplied explicitly or
resolved from the reactive Up, Down, and Flat palette roles.
_Avoid_: Candle style, series color

**Right-Anchored X Scale**:
An X-axis scale interaction that keeps the pointer-down viewport's right-edge logical index fixed
while the captured logical index follows the pointer. Bars beyond that edge remain outside the
Plot as spacing changes; the anchor does not switch to the last visible or resident Bar.
_Avoid_: Center zoom, cursor-centered zoom

**Auto Price Scale**:
A forced Y-axis mode whose domain is exactly the lowest Low and highest High visible in the plot,
without additional price padding. It remains active through Plot navigation until an explicit
Y-axis drag hands control to Manual Price Scale.
_Avoid_: Fit content, reset scale

**Fit Price Scale**:
A one-shot action that installs the current visible extrema as a Manual Price Scale domain; later
drag interactions may move or resize that domain without another automatic fit.
_Avoid_: Auto Price Scale, persistent auto

**Chart Shape**:
A user-authored, coordinate-bound visual overlay that can be highlighted, selected, and resized
through handles without making a Series selectable.
_Avoid_: Series, annotation widget

**Shape Handle**:
A fixed-physical-size SDF control exposed on a selected Chart Shape edge, corner, or endpoint for
resizing that Shape.
_Avoid_: Control point, resize widget

**Trade Record**:
An application-supplied execution observation with stable identity, UTC Chart Time, price, side,
and quantity, visualized independently of market-data Series and Chart Shapes.
_Avoid_: Bar, order, Chart Shape
