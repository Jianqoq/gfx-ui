# Prepared native text flow

TextWrap chooses legal word/glyph break opportunities. TextWrapStyle is a separate inherited
policy: Auto retains ordinary Cosmic Text layout; Balance reduces line-width variance within
each forced paragraph without changing its row count. It uses the Chromium limit of six greedy
rows. A longer paragraph retains Auto, and resizing it to six rows makes it eligible again.
Balance scores the legal breaks against the full host width, including the final row. A single
narrower trial width could never produce some of the balanced arrangements because it still
fills intermediate rows greedily. The scorer reuses advances from the existing shaped clusters
and considers the complete paragraph. Marker-specific, glyph-only and other unsupported
projections keep the bounded logical-pixel width search. Both paths retain the source bytes,
shaping and host extent. Browser line break selection is UA-defined.

Pretty scores alternate legal breaks when greedy wrapping leaves a short, unbreakable final
fragment. It preserves the row count and borrows all rows before the last four. Within the
selected tail the score favors fuller intermediate rows and a final row with more than one
breakable unit. It slices the original shaped clusters and uses the full host width and original
byte indices for alignment, hit testing and selection. Unwrapped text, non-overflowing ordinary
rows and an already substantial final row retain their original layout. The paragraph that owns
a clamp or end-ellipsis marker keeps its existing marker-specific path. This uses the renderer's
existing Unicode break opportunities and does not claim identical hyphenation rules across
browsers. [Chromium score-based line breaking](https://chromium.googlesource.com/chromium/src/+/7080062aac0539720300be8a6a052d14e50506b7/third_party/blink/renderer/core/layout/inline/score_line_breaker.cc)

`Text::fit_wrapped_width(true)` opts into fit-content width when a finite column
forces soft wraps. The longest painted row alone can be narrower than the available column,
which previously fed back into layout as a different wrap width. The measurement keeps the
column width for multirow paragraphs and accepts the normal larger width of an unbreakable word.
Short paragraphs, forced breaks and unbounded measurements keep their ordinary intrinsic widths.
The policy reads the already prepared rows and adds no shaping pass.

One Text-owned prepared view is shared by Taffy height measurement, paint, span decoration,
pointer hits, caret and selection geometry, and projected visual-row cursor movement. Native
alignment uses the full host extent after selecting breaks. Block clamping selects the visible
source prefix first, then balances only those shaped clusters together with a virtual marker.
The unchanged tail is borrowed row by row, without copying its glyph arrays. Existing LineClamp
semantics remain: intrinsic height uses the first N rows, while range geometry addresses source
before caller-owned overflow clipping. A taller box may reveal later rows. Real Chromium Range
geometry confirms these untruncated coordinates even with overflow hidden. Copy retains the
complete logical source.
CSS-style inline overflow uses TextEllipsize::InlineEnd. It filters the paint of overflowing
prepared rows using their physical cluster bounds. RTL rows retain clusters at the right and
attach the marker immediately to their left. LTR rows retain clusters at the left and attach
the marker to their right. In a very narrow box the first cluster remains available for normal
clipping. The overflow marker and the remaining ink share the existing content clip, baseline
and span paint path. A row that fits keeps its complete ink and needs no marker shaping.

The source layout and pointer geometry stay complete. The paint projection shares those
positioned glyphs and groups connected grapheme and glyph clusters before clipping. Source
measurement, selecting, copying and accessibility retain the original text and positions.
Wrapping remains a separate TextWrap declaration. A shadcn truncate recipe combines InlineEnd
with TextWrap::None. [CSS Overflow](https://www.w3.org/TR/css-overflow-3/#text-overflow)

Paragraph End ellipsis retains Cosmic's cutoff and first-span marker attributes. Password views
reflow only their mask, with grapheme mappings back to original editing cursors.

TextDirection is an inherited paragraph base direction for bidi shaping. Auto delegates
to Cosmic's first-strong rule. TextAlignDirection continues to control only the logical
Start and End edges. Direction changes keep original bytes and source cursor indices.

Within one odd-level word, Cosmic Text appends independently shaped font runs in
source order. A font boundary can then put punctuation on the wrong side of a
right-to-left word. The prepared view detects disordered clusters at incompatible
attribute boundaries and restores their order before the official line layout.
Equal-cluster glyphs retain the shape engine's order. Ordinary correctly ordered
words keep their cached glyphs; an affected paragraph reuses its shaping with an
owned layout projection. Wrapping, ellipsis, alignment, range geometry and paint
consume the corrected rows. The Buffer still owns the unmodified logical source
and the official Cosmic Text dependency remains pinned.

Cosmic Text's single-line layout draws an initial opposite-direction word but can omit
its advance from an unellipsized no-wrap row. Measure the full logical width from cached
shaped words for affected paragraphs and project those same rows against the host width
for paint and hit geometry. The same upstream ambiguity applies to End ellipsis when the first
visual row owns the budget. In that path the renderer projects a zero-word initial span over
an owned copy of the shaped paragraph. Cosmic uses a distinct position for the first real
word, then measures and truncates with its normal glyph and marker rules. Intrinsic measurement
and display geometry share the projected result. Normal rows retain their source cache. Neither
projection changes the Buffer or the official Cosmic Text dependency.

The source buffer remains authoritative and may retain ordinary greedy Cosmic cached rows.
Use Text::with_prepared_layout for actual prepared visual rows; its callback borrows display
source and cached projection together, and returns None before preparation is current. It does
not expose an escaped RefCell borrow. Password display source contains the mask. Existing raw
get_buffer remains application-readable logical editing content, not a display-layout API.
The prepared view's revision is a cache key for local rows and glyph geometry on one Text.
Read content_to_window separately for presentation changes. Taking get_buffer_mut retires
the active script fallback projection before granting editing access. A read-only comparison
of revisions and glyph allocations verifies reuse without retiring the projected rows.

Rich Text spans can override the preferred script fallback locale. The ranges
follow source line and byte coordinates, independently of glyph order or caller
metadata. Preferred fallback chooses one locale per grapheme. A boundary inside
that grapheme delegates the whole cluster to the existing shaping path. Known
buffer edits apply their insertion and deletion coordinates to the ranges. An
insertion at the start of a line uses the paragraph's default, matching the
editor's attribute rule. Whole-buffer replacement and caller-owned raw buffer
edits start with the owning Text scope. Reactive rich content builds fresh
ranges from its declarations. Both paint and layout consume the same prepared
physical faces.

Source/style/wrap changes retire prepared geometry. Width, height and scroll changes prepare
the necessary view; stable paint-only changes reuse original shaping and projected glyph arrays.
Greedy viewport preparation alone is insufficient for mixed fonts: reflow may reduce the sum
of line heights and reveal a paragraph that Cosmic has not shaped. Preparation extends its
official per-paragraph cache through the projected visible extent, without additionally shaping the distant tail. Intrinsic
measurement may independently need the whole source to discover its unconstrained size. A failed-first mixed-font regression covers that root cause.

Visual-row keyboard movement is independent of viewport clipping. It prepares only a needed
offscreen paragraph, retaining the current viewport, visible glyph arrays and preferred physical
X coordinate. Caret and keyboard share the same source-affinity rule, while a row-local hit view
reuses Tileink's grapheme/BiDi mapping without computing another paint baseline. Cache entries
record readiness separately from whether balancing improved that paragraph. On-demand preparation
shares the visible no-wrap bidi projection. Without it, the first Down into an offscreen
opposing-direction line used the upstream row's wrong X coordinates and moved to the opposite
end of an identical paragraph. Unwrapped text without a line budget uses the same
physical X for default vertical motion, even when a row is initially offscreen. Repeated
navigation must not reflow unchanged paragraphs or discard later visible cache entries. A failed-first
short-viewport regression covers Down, Home and Up beyond the displayed rows.

Every direct source-mutation entry retires both row arrays and readiness before notifying
selection observers. Dirty flags alone are insufficient: multiple input events can run before
the next frame. Failed-first regressions reproduced Up/End returning byte 27 for a four-byte
replacement and an old clamp hit returning byte 76. Editing handles, explicit buffer edits,
eager property materialization and set_buffer now share immediate retirement; unready marker
hits are ignored. This fixes cache lifetime at the source boundary, rather than delaying input
or repairing an out-of-range cursor afterward.

The shared Tileink adapter supplies UI baseline, visibility, metadata/color grouping and hit
rules for both source and projected rows. Do not add component-local glyph copies, baseline
offsets, another painter, or independent reflow in event handlers.

Regression coverage includes actual bundled Inter/Chromium break cases, sparse inherited
declarations, full-host LTR/RTL alignment and justification, forced CRLF groups, clamp/End
cutoffs, original glyph/font/metadata preservation, selected text, masked graphemes, visual
cursor affinity, mixed-span heights, and stable paint frames. Official Taffy and Cosmic Text
remain unchanged.

Primary definitions:
- https://drafts.csswg.org/css-text-4/#text-wrap-style
- https://developer.chrome.com/docs/css-ui/css-text-wrap-balance


## Explicit selected glyph foreground

Text::selection_foreground(brush) and TextSelectionHandle::foreground_state() supply an
optional selected-glyph brush. None (the default and clear_selection_foreground result)
preserves each original span's ink. Changing only selection_color changes only the background.
An author-specified background must not silently force white foreground; installed Chromium
selection captures demonstrate that distinction.

Text reads its prepared local range boxes once for both selection background and glyph ink.
Only an explicit foreground retains the prepared uniform/span layouts, clamp marker and paint
metadata. Range/visibility/foreground changes rebuild the brush domains from those layouts,
without taking a FontSystem/TextContext or reshaping/reflowing text. Stable selection frames
reuse their retained scene. Ordinary labels and background-only selections retain their compact
path, without another dormant prepared paint cache. Clearing foreground restores original span
paint and releases the optional cache.

Source/font/style/layout invalidation replaces that prepared cache through normal Text
preparation. Relative image/gradient foreground paint also keys its resolved content extent,
even when the original solid, left-aligned unwrapped text does not otherwise depend on size.
Renderer-resource renewal re-registers a selected image brush before it is reused. The frame
cannot publish a partly rebuilt or invalid-brush scene.

Tileink partitions the glyph draw's half-open local device-pixel domain, sharing one glyph
run across brush sections. Transparent foreground replaces original glyph paint rather than
covering old ink with a transparent overlay. Its fine composition checks inverse-transformed
local bounds as well as the world AABB, including retained fractional scale and rotation.
This fixes the missing shared foreground seam and transformed-domain overlap at their source;
no component-specific glyph copies, alternate shaper, or dependency forks are added.

This API covers glyph foreground, not a claim of complete CSS highlight decoration/UA-default
selection parity. Underline ownership and its existing authored paint remain separate.

## Selection paint extents

This root fix separates logical source ranges from their painted highlight. Browser
DOM Range font rectangles do not measure highlight backgrounds: the recorded Badge
case has a 15px DOM rectangle but a 16px painted background in both implementations.
The original frozen selection-ink evidence is retained; no background-height fix is
inferred from that geometric difference.

TextSelectionBox::Line is the default paint policy: the prepared line plus font
ascent/descent overflow. TextSelectionBox::Font covers those font extents at the
same prepared baseline. The single-line native editor chooses Font; multiline
editors keep Line. Text::selection_paint_box / handle.set_paint_box affect only
painting. selection_rects, range_geometry, hit testing, caret geometry, copied
source and password source/display mapping keep their existing contracts.

A noncollapsed selection lazily prepares row font metrics and a source-font space
advance. Ordinary labels and collapsed editors do not allocate this row cache.
Its key is the shared flow revision; source, font, wrap, size and scroll preparation
retire stale geometry. Pointer-range changes reuse existing rows and glyph arrays
without a FontSystem, shaping, reflow, or another animation driver.

Hard breaks and continued soft wraps paint a source-font space past the selected
row. An empty selected paragraph therefore remains visible. Starting at the next
soft row does not paint the preceding row's gap; selecting only a newline still
paints its gap. Word/WordOrGlyph's omitted trailing blank is distinct from that
continuation gap: its selection uses the official cached ShapeGlyph advance and
original UTF-8 indices, without restoring glyphs to layout or editing source.
Overlapping/touching row fragments merge before paint so translucent backgrounds
cannot blend twice.

Both highlight edges round once to the local device-pixel grid before the
caller-owned overflow clip. Background and explicit glyph foreground consume the
same rectangles. Retained affine presentation remains in the existing renderer;
this does not claim universal browser raster/transform equality. Source mutation
still cannot publish a partially prepared frame. A direct-buffer regression
checks immediate retirement; property-driven source materialization retains the
normal frame preparation barrier.

Mixed-font CSS strut leading, single-line browser internal centering, platform/UA
default colors, highlight decorations and broader document-selection interaction
remain separate fidelity gates. No Taffy/Cosmic fork or component-specific baseline
offset is introduced.

A range first becoming visible after scene finalization prepares missing paint metrics at
Text render too; it does not wait a frame or reshape. The background uses one nonzero
compound path, so overlapping font boxes under tight leading form one alpha domain.
A failed-first GPU test compared the overlap with an independent single-fill rectangle:
previously [64,142,216] instead of [128,180,229]. It covers immediate/retained paint at
1x/1.25x/2x. Image/gradient background brushes resolve against the Text content extent,
which participates in the retained cache key. Solid backgrounds remain extent-independent.

## Shared glyph fill

DynChildren can paint descendant glyphs with a linear gradient in the host's local
presentation space. Nested multi-part titles therefore share a continuous gradient
even when individual text leaves have different origins or affine transformations.
The paint projection preserves the gradient's scalar field through the actual
pixel-fitted presentation basis. Ordinary portal passes escape the scope.

The scope replaces base and rich-span glyph paint, including the clamp marker.
An explicit selected foreground takes precedence within the selection. SVG
currentColor, underlines, layout and accessibility stay independent.
Geometry and animation updates reuse the optional positioned glyph cache already
used by selection paint. Ending the scope restores authored paint and releases
the cache when selection no longer needs it. Ordinary labels keep their compact
recording path.

Font-relative paint extents use the zero glyph's actual advance in the paint
owner's resolved typography. Callers cache this metric with size, face, weight,
and font features. It follows the [CSS ch measurement](https://drafts.csswg.org/css-values-4/#ch)
and does not include extra letter spacing.

## Inline-start exclusion

Text::wrap_around_start reserves the authored rectangle only on intersecting visual rows.
The calling layout owns the separate element's position and supplies the logical extent and
direction. Word-wrapped, unclamped text uses greedy breaks while the exclusion is active.
A word that cannot fit in the narrowed line starts below the rectangle. Subsequent rows
resume the full width. Short rows or hard paragraph breaks do not implicitly end exclusion.
An absent or nonpositive extent restores the authored wrapping policy.

The projection consumes complete shaped clusters and reuses the original paragraph's font
IDs, BiDi levels and source byte indices when rewrapping the remaining glyphs. This corrects
the slot layout's full-height loss of width at the measurement source. Taffy measures the
same rows used for paint and pointer geometry. An affected paragraph owns all its projected
rows. Clamped projections can still borrow their unchanged trailing rows. Normal text keeps
the original measurement and shaping paths. No dependency patch or secondary painter is needed.



## Replaced inline object metrics

Text accepts validated logical width, height and baseline for spans containing
the U+FFFC object replacement cluster and matching span metadata. Supply metrics
once through `set_inline_objects` and update them when the corresponding object
size changes. The original buffer and selection remain authoritative. Changing
only the object metrics invalidates measurement and prepared rows immediately.
Duplicate metric keys and invalid dimensions are rejected before replacing the
current set.

The shared geometry projects official Cosmic Text glyph clusters using the
object's intrinsic advance. An object occupies one indivisible cluster and
contributes its ascent and descent to the line strut. Taffy measures those
prepared rows. Text paint and underlines skip the placeholder, while pointer
and caret geometry preserve its logical source position. An ordinary glyph can
share the same metadata without becoming an object. Min-content, forced
paragraphs, LTR and RTL use the same metrics. Empty metric sets retain the
normal text path.

The replacement glyph for an inline object contributes the paragraph's resolved
font and nominal line height before the object's own ascent and descent can
expand the row. Its fallback face and paint-span font attributes have no box
of their own. A row containing only the marker previously used that glyph's
fallback face, moving a 24px Inter row baseline from 18px to 17px. The same
projected shape feeds wrapping, Balance and inline-start exclusion, so they
share the root strut even when the marker falls on a different visual row.
Preparation resolves the root font once when object rows need recomputing.
Min-content scratch measurement applies the same strut and object extents
without modifying the placed rows. The original source glyph and editing
indices remain intact. This follows
[CSS line-box leading and the block strut](https://www.w3.org/TR/CSS22/visudet.html#line-height).

`TextPreparedLayout::inline_objects` reports each instance's bounds in the Text
content coordinates. Its `content_to_window` affine lets a parent place an
existing native child in the same frame. That parent owns the child, provides
its measured metrics and handles application input and accessibility. The
projected-scene regression keeps one native child and its focus owner through a
width change. The same projection is used by consumers that mount focusable
controls within paragraphs.

## Prepared optical font instances

A size-dependent named family can bind a source face to exact optical instances.
Configure `Family::Optical` with a static `OpticalFontFamily` as the window's
default family and supply the normal source font with `Window::load_fonts`.
Opening that window loads the prepared faces once. Give those faces unique
family names in the embedded font data. The optical names are kept out of
implicit fallback and generic-family repair, and remain available to explicit
selection.

Text selects a loaded face using the effective logical size, clamped at the
descriptor's optical upper limit. Unlisted coordinates and unavailable faces
use the named source family. The descriptor represents a precomputed set and
matches exact sizes by default. Asset providers with a uniformly sampled
collection can opt into a size resolution through `OpticalFontFamily::with_size_resolution`.
The lookup rounds to the sampling grid and keeps
the source family fallback for missing samples. Prepared alias names get a
shared lookup index so fallback resolution does not scan the size table. The optical choice belongs to
the shaped face across intrinsic measurement, rich runs, normal leading,
clamp markers, password display and paint. Editing reuses the last prepared
family and mapped weight until typography changes. The resolver leaves
authored sizes and baseline policy independent from face choice. Font data
and glyph cache keys are shared by existing native measurement and paint.

## Preferred script font families

An OpticalFontFamily can attach ordered script-family preferences through
`with_preferred_fallbacks`. The order is applied using the owning FontSystem's
document locale. The selected primary face keeps every grapheme it covers.
A missing grapheme may choose a loaded preferred family that covers the whole
cluster. Fontdb determines the fallback family's closest style and stretch;
within that result variable fonts keep the requested weight and static fonts
use their nearest installed weight, preferring the heavier face on a tie.
Cosmic Text still owns shaping and its last-resort fallback for unresolved
clusters. Emoji presentation and partially styled graphemes continue using
the existing path unless a script preference covers a whole cluster.

The issue was in physical face choice: Cosmic's named script and common
fallback passes require an exact or variable weight. In a 500-weight Inter
title that lacks Arabic glyphs, this rule could skip the preferred Segoe UI
family even though that family has usable 400 and 600 faces. The preparation
layer inserts a family and physical weight for only the missing clusters.
It preserves logical characters, byte ranges, authored weights, colors,
line metrics, and metadata. The same buffer supplies layout, paint,
selection, and caret navigation. Standalone measurement shares the resolver.

Only affected lines retain their original attribute lists. Mutable buffer
access, editor transactions and property replacement restore these lists
before changing text or inheriting span styles. The next preparation folds
the same policy into the new input. Paint, scrolling, and width-only updates
reuse the resolved spans. Password masking bypasses the source fallback
projection. Ordinary unconfigured text takes the existing path; ASCII-only
text with no Latin preferences skips the resolver entirely.

The Windows regression first selected Dubai Medium. It requires the loaded
Segoe UI Semibold as the preferred physical face at a requested weight of
500, retains Inter for adjacent Latin and spaces, and checks standalone
measurement. The editing regression protects explicit rich fonts and span
metadata during a mixed-script insertion and mutable-buffer read.

## Resting glyph raster placement

Fitted Text keeps the same integer device-pixel baseline and cached raster
sampling grid. For unit-scale resting text it carries the authored horizontal
origin to the nearest quarter of a device pixel. That offset enters the glyph
mask lookup and underline placement inside the local scene. A selection uses the
same origin before snapping its background and foreground edges. Taffy boxes,
hit geometry, caret source positions and line measurement continue to use the
authored layout.

This fixes the loss of horizontal positioning caused by fitting the entire text
leaf origin on both axes. Moving a leaf by half a pixel could move its ink by
zero or one pixel. Passing a fractional transform through a cached bitmap
instead spreads existing coverage over adjacent pixels. The glyph-phase path
keeps the integer outer transform and produces the correct mask directly.

The phase invalidates only local text paint. Whole-device-pixel moves reuse the
same scene. A presentation reference carries the resting phase through animation,
so changing only the current presentation keeps the same local mask. Existing
unsnapped and non-unit-scale paths preserve their transform behavior. The native
DX12 test compares cached UI text with direct phase-aware glyph recording at 1×,
1.25× and 2× and checks that grayscale edges remain neutral.

### Layout baseline fitting

`TextBaselineFit::LayoutThenDevice` fits each absolute resting line baseline to
the logical grid and then to the device grid. Content-origin fitting can round
away the phase needed for the completed baseline. At 125%, a text box starting
at 54 logical px and a 15px baseline would feed 86.75 physical px into glyph
rasterization even though the authored baseline maps to 86.25 physical px.
The layout baseline policy places that line at physical row 86.

The fitted offset enters the native glyph-mask lookup. The scene still uses an
integer outer translation, and no cached bitmap is fractionally resampled.
Each wrapped line, its underline and its clamp marker use the line's own
baseline. Authored Taffy boxes, text selection boxes, carets, type metrics and
hit testing keep their exact logical geometry. The placement follows the same
resting presentation reference as horizontal glyph fitting and respects the
same unit-scale and opt-out gates. Native Text keeps content-origin fitting by
default. Component libraries can opt in through an inherited `TextStyle`.

The Windows DX12 regression compares multiline cached masks with directly
placed glyphs at 1×, 1.25×, 1.5× and 2× in immediate and retained recordings.
This follows the Chrome control's observed placement. Blink rounds the
line's vertical paint offset and retains its unrounded selection offset, and
the prepared line baseline has an integral offset within that logical line.
[Blink's inline text paint placement](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/core/paint/text_fragment_painter.cc#L85-L94)

## Shaped span projections

Cosmic Text resolves decorations from the current attributes using each span's
logical byte range. Scored wraps and ellipses retain the original glyph offsets.
Use the lowest retained start and highest retained end even for visual RTL order.
Layout-only markers have an empty range at their insertion point. A reflow
after an exclusion moves the logical start past the consumed prefix.
