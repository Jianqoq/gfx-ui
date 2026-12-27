# Native style transitions

Rect::style_transition(ctx, Some(StyleTransition::controlled(&policy))) opts one existing surface
into automatic transitions over its live declarations. StyleTransition::new accepts a static
policy; easing can be set explicitly. Passing None restores the latest authored declarations.

This exists because an explicit Motion target does not implement a component's CSS transition
on subsequent consumer-owned style changes. Progress's source transition-all exposed that gap.
The adapter observes native declarations during preparation and presents separate sampled values.
It never replaces their state subscriptions or creates a second widget/layout node.

## Ownership and execution

The existing window MotionManager executes each lazily allocated, reusable property track.
There is no component timer, wall-clock read or independent easing/timeline engine. The default
150ms duration comes from the caller's policy; the default curve is (.4,0,.2,1).
Interrupted transitions start from the displayed value and preserve CSS reversal shortening.
Eased progress may exceed 1 before time ends: it must not be treated as a completion signal.

`MotionProps::css_reversal(true)` shares that reversal history for explicit, single-iteration
scalar tweens. The driver keeps its authored declaration separately from its effective shortened
duration. In-flight reversals use the eased progress of the last accepted sample. A third target
starts a new history at the displayed value. Negative delays shorten with duration and positive
delays keep their authored length. Repeat, spring, and explicit orchestration restarts use their
native playback behavior. Style-driven wrappers can supply the CSS default while respecting the
caller’s explicit setting. [CSS transition reversal](https://www.w3.org/TR/css-transitions-1/#faster-reversing)

The owner has one scope/retirement lease. Foreign/retired configuration fails before changing
working resources. Policy subscriptions retire with the native node/window, including when Rust
code retains the surface. Disable/reconfigure reuses the existing lifetime registration. Instant
updates synchronize reusable frames, so enabling animation later cannot revive an old endpoint.
Instant mode creates no animation slots.

## Declarations and presentation

The current schema covers 37 fields: dimensions and constraints, physical insets, padding,
margins, border widths, gaps, flex basis/grow/shrink, aspect ratio, opacity, four radii, solid
background/border colors, and backdrop blur/saturation. Zero/auto/image transitions are discrete
where the native representation is not interpolable. Same-unit percentages remain percentages,
so parent resize does not retarget them through an old pixel measurement.

Official Taffy 0.15.1 exposes calc handles, but its TaffyTree resolver returns zero. Mixed nonzero
pixel/percentage interpolation therefore remains discrete. Do not resolve it against a previous
parent/own layout, maintain a Taffy fork or call that a complete CSS implementation. Mixed-unit
calc, other CSS properties (including shadows, rings, transforms and inherited text styles) remain
source-fidelity work. This adapter does not narrow the full shadcn port's completion target.

Paint-only output never marks Taffy layout dirty. Layout values use a cloned presentation style;
the widget's authored Style and reactive inputs stay intact. Existing explicit native Motion
overrides keep their precedence. Border width presentation is shared by layout and real paint;
using the raw target in the painter caused the border to jump before its layout transition.

Solid colors retain their declaration's interpolation domain. Ordinary RGB uses premultiplied
sRGB. color_in / border_color_in can select StyleColorSpace::Oklab for modern theme declarations;
a later ordinary color setter restores legacy RGB semantics. Mixed modern/legacy endpoints use
OKLab. The actual browser oracle distinguishes rgb() from color(srgb ...). Compositing, glyph rasterization and normal
Brush interpolation retain their existing rules. The snapshot uses a fixed array; paint storage
is reused during an active transition. Ordinary surfaces allocate no transition runtime.
