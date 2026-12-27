# Native Motion bindings

All native animation entry points live under `gfx_ui::motion`. `Motion<W>` describes subtree
targets, interactions, projection and presence. `motion::binding` drives native number/Brush
properties and application-specific typed outputs through the same `gfx_motion::Playback` engine.
The old public `gfx_ui::animation` module is removed; it has no compatibility aliases or duplicate
sampler. Existing component behaviors are migrated, including components awaiting later extraction.

## Interface migration

| Removed interface | Motion interface |
| --- | --- |
| `gfx_ui::animation` | `gfx_ui::motion::binding` |
| `Animation`, `AnimationId`, `AnimationState` | `Binding`, `BindingId`, `BindingState` |
| `AnimationManager`, `AnimationEdit`, `AnimationTrack` | `MotionManager`, `BindingEdit`, `BindingTrack` |
| `PropertyAnimation`, `BrushAnimation` | `NumberTrack`, `BrushTrack` |
| `PropertyAnimationTrigger`, `BrushAnimationTrigger` | `NumberMotion`, `BrushMotion` |
| `RepeatMode` | `BindingRepeat` |
| `VisualTransition` | `MotionPolicy` (also exported by `gfx_ui::motion` and `gfx_ui`) |
| `BuildContext/EventCtx.animation_manager` | `motion_manager` |
| `manager.builder(owner, duration)` | `manager.binding(owner, duration)` |
| Function-based `animation::easing` / `motion::binding::easing` | `gfx_ui::motion::Ease` from the pinned Motion core |

`Keyframe.time`, `BrushKeyframe.time` and direct track update progress now use f64.
`build_with_trigger`, `on_complete` and manager controls retain their lifecycle semantics. `NumberMotion::animate/cancel/is_alive` and
`BrushMotion::animate/cancel/is_alive` remain reusable commands. The names describe native
bindings, not another animation executor.

All easing uses `gfx_motion::Ease` directly. The legacy f32 function library and its native
reexport are deleted, including the duplicate Bezier solver and unused presets. Motion's pinned
`EaseIn`, `EaseOut` and `EaseInOut` definitions are authoritative; old same-name polynomial
implementations are not compatibility requirements. Existing cubic/quintic aliases now request
the corresponding standard in/out/in-out Motion easing. Custom curves use explicit f64
`Ease::Custom` functions backed by their own design parameters, not the removed library.

The core's cached `InterpolationRange` selects a segment before local Motion easing. Easing must
not retime offsets or clamp overshoot. Numbers narrow only at native output; unrepresentable f32
output rejects playback and paired writes atomically. Brush animation shares Motion's color mixer
and f64 geometry. `BrushTrack::with_interpolator` accepts a pure component-specified mixer for CSS
OKLab or another required color space. Retargeting preserves that choice. Live endpoints and final
output are checked independently of the selected mixer; invalid input cannot be hidden by it.

## Required semantics

- A binding belongs to a real native owner; actual owner removal releases outputs, callbacks,
  queued triggers and deadlines. Persistent trigger objects cannot revive it.
- Reactive keyframe endpoints remain live. Every number/Brush sample is validated before any
  paired output commits. Both current-value aliases are updated before either callback runs.
- Global pause/resume applies already queued typed triggers in order. Later triggers may start
  a fresh run. Clearing the manager retires typed bindings, core tracks and owner-scoped sources.
  A reused manager retains its clock origin so a retained MotionValue can attach again.
- A running indefinite binding reverses from its current finite playhead. Starting backwards
  with replacement keyframes uses the end of the first authored iteration.
- Retargeting uses the caller's current sampled output. Component-specific reversal shortening,
  CSS premultiplied OKLab mixing, and reduced-motion policies belong to their adapters.
- `MotionPolicy::{Instant, Animated(Duration)}` retains normalized zero-duration handling. An
  instant policy publishes synchronously without allocating a dormant binding.
- A typed binding's cancel freezes its last accepted native output and clears queued playback.
  Core MotionValue cancellation retains upstream's rewind semantics; neither contract is silently
  changed by this interface migration.
- Completion follows accepted terminal output. Reusable trigger cancellation/replacement cannot
  deliver a stale completion for a new logical run. One window samples all bindings and node
  tracks with the same captured frame timestamp.

The migration changes ownership/naming at the public interface and removes the old entry point;
it does not delete component motion or substitute arbitrary spring presets for authored CSS rules.

`MotionContext::bind_values` is the grouped MotionValue counterpart: changed inputs publish one
complete checked snapshot before completion callbacks. Input aliases keep their positions while
subscriptions are unique. Outputs retain weak inputs and owner retirement releases them immediately.
SVG geometry uses the compiled SvgPathData/SvgPathMorph binding rather than per-frame SVG parsing.
