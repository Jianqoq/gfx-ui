//! Native node integration for the UI-independent `gfx_motion` engine.
mod context;
mod controller;
pub(crate) mod css_reversal;
mod orchestration;
pub use gfx_motion::variants::When;
mod drag;
mod feedback;
mod membership;
pub(crate) mod native_style;
mod presence;
mod projection;
mod props;
mod registry;
mod scroll;
mod shared_layout;
mod svg_path;
pub use gfx_motion::svg::{Origin as SvgOrigin, Transform as SvgTransform};
pub use shared_layout::LayoutGroup;
pub use svg_path::{SvgPathBuffer, SvgPathData, SvgPathMorph};
mod sequence;
mod sources;
mod style_transition;
pub use style_transition::{StyleColorSpace, StyleTransition};
mod tap;
mod value_binding;
mod widget;
pub use context::MotionContext;
pub(crate) use context::NativeRuntime;
pub use controller::MotionController;
pub(crate) use controller::finish_measurements;
pub use drag::{
    Drag, DragConstraintRef, DragControls, DragStartOptions, DragTargetModifier, DragTransition,
    PanEvent, PanPhase,
};
pub use gfx_motion::gestures::{
    AxisConstraints, Constraints as DragConstraints, Elastic, PanInfo, Point,
};
pub use gfx_motion::timeline;
pub use gfx_motion::variants::{AnimationType, Property, Variants, Visual, visual};
pub use gfx_motion::variants::{DynamicVariants, VariantData, VariantInputs, VariantResolver};
pub use gfx_motion::{
    AnimationGroup, AnimationHandle, Ease, Inertia, InertiaOptions, MotionValue, PlaybackOptions,
    Repeat, Spring, SpringOptions, Transition, spring, tween,
};
pub use presence::{
    AnimatePresence, ExitCompletion, PresenceChild, PresenceHandle, PresenceMode,
    PresenceRegistration,
};
pub use props::{Layout, MotionProps};
pub use scroll::{ScrollOptions, ScrollTarget, ScrollValues};
pub use value_binding::ValueBinding;
pub use widget::Motion;
pub mod binding;
pub use binding::{MotionManager, MotionPolicy};

pub(crate) fn has_active_drag(scene: &crate::app::Scene, tree: &crate::layout::LayoutTree) -> bool {
    scene
        .window_shared
        .existing::<drag::registry::Registry>(tree.scope())
        .is_some_and(|registry| registry.is_active())
}
