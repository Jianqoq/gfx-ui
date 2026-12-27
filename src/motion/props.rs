use super::{AnimationType, Property, Transition, Visual};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    None,
    Position,
    Size,
    PositionAndSize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct MotionProps {
    pub(crate) initial: Option<Visual>,
    pub(crate) initial_target: bool,
    pub(crate) animate: Visual,
    pub(crate) animate_explicit: bool,
    pub(crate) auto_dimensions: [bool; 2],
    pub(crate) layers: BTreeMap<AnimationType, Visual>,
    pub(crate) transition: Option<Transition>,
    pub(crate) css_reversal: Option<bool>,
    pub(crate) property_transitions: BTreeMap<Property, Transition>,
    pub(crate) orchestration: Option<super::orchestration::Options>,
    pub(crate) child_stagger: Option<super::orchestration::ChildStagger>,
    pub(crate) layout: Layout,
    pub(crate) layout_id: Option<String>,
    pub(crate) layout_group: Option<super::LayoutGroup>,
    pub(crate) layout_dependency: Option<u64>,
    pub(crate) crossfade: bool,
    pub(crate) variants: super::Variants,
    pub(crate) dynamic: gfx_motion::variants::DynamicVariants,
    pub(crate) custom: Option<gfx_motion::variants::VariantData>,
    pub(crate) labels: gfx_motion::variants::VariantLabels,
    pub(crate) initial_labels: Option<Vec<String>>,
    pub(crate) inherit: bool,
    pub(crate) drag: super::drag::options::Options,
    pub(crate) drag_reference: Option<super::DragConstraintRef>,
}
impl Default for MotionProps {
    fn default() -> Self {
        Self {
            initial: None,
            initial_target: false,
            animate: Default::default(),
            animate_explicit: false,
            auto_dimensions: [false; 2],
            layers: Default::default(),
            transition: Default::default(),
            css_reversal: None,
            property_transitions: Default::default(),
            orchestration: None,
            child_stagger: None,
            layout: Default::default(),
            layout_id: None,
            layout_group: None,
            layout_dependency: None,
            crossfade: true,
            variants: Default::default(),
            dynamic: Default::default(),
            custom: None,
            labels: Default::default(),
            initial_labels: None,
            inherit: true,
            drag: Default::default(),
            drag_reference: None,
        }
    }
}
impl MotionProps {
    pub fn when(mut self, when: super::When) -> Self {
        self.orchestration.get_or_insert_with(Default::default).when = when;
        self
    }
    pub fn delay_children(mut self, milliseconds: f64) -> Self {
        self.orchestration
            .get_or_insert_with(Default::default)
            .timing
            .delay = milliseconds;
        self
    }
    pub fn stagger_children(mut self, milliseconds: f64) -> Self {
        self.child_stagger = None;
        self.orchestration
            .get_or_insert_with(Default::default)
            .timing
            .stagger = milliseconds;
        self
    }
    /// Resolve grid/center/edge easing once when the child gate opens, using its live count.
    pub fn stagger_children_with(
        mut self,
        interval: f64,
        options: gfx_motion::timeline::StaggerOptions,
    ) -> Self {
        self.orchestration
            .get_or_insert_with(Default::default)
            .timing
            .stagger = 0.0;
        self.child_stagger = Some(super::orchestration::ChildStagger::Automatic(
            interval, options,
        ));
        self
    }
    /// Supply a precompiled plan, including caller-injected random order. Its count must match.
    pub fn stagger_children_plan(mut self, plan: gfx_motion::timeline::Stagger) -> Self {
        self.orchestration
            .get_or_insert_with(Default::default)
            .timing
            .stagger = 0.0;
        self.child_stagger = Some(super::orchestration::ChildStagger::Prepared(plan));
        self
    }
    pub fn reverse_children(mut self, reverse: bool) -> Self {
        self.orchestration
            .get_or_insert_with(Default::default)
            .timing
            .reverse = reverse;
        self
    }
    pub(crate) fn transition_for(&self, property: Property, from: f64, to: f64) -> Transition {
        self.property_transitions
            .get(&property)
            .copied()
            .or(self.transition)
            .unwrap_or_else(|| {
                gfx_motion::transition::default_transition(property.name(), &[from, to])
            })
    }
    pub fn drag(mut self, axes: super::Drag) -> Self {
        self.drag.axes = axes;
        self
    }
    pub fn drag_listener(mut self, enabled: bool) -> Self {
        self.drag.listener = enabled;
        self
    }
    pub fn drag_momentum(mut self, enabled: bool) -> Self {
        self.drag.momentum = enabled;
        self
    }
    pub fn drag_direction_lock(mut self, enabled: bool) -> Self {
        self.drag.direction_lock = enabled;
        self
    }
    pub fn drag_propagation(mut self, enabled: bool) -> Self {
        self.drag.propagation = enabled;
        self
    }
    pub fn drag_constraints(mut self, constraints: gfx_motion::gestures::Constraints) -> Self {
        self.drag.constraints = constraints;
        self.drag_reference = None;
        self
    }
    pub fn drag_constraints_ref(mut self, reference: super::DragConstraintRef) -> Self {
        self.drag_reference = Some(reference);
        self
    }
    pub fn drag_elastic(self, elastic: f64) -> Self {
        self.drag_elastic_edges(
            gfx_motion::gestures::Elastic::uniform(elastic),
            gfx_motion::gestures::Elastic::uniform(elastic),
        )
    }
    pub fn drag_elastic_edges(
        mut self,
        x: gfx_motion::gestures::Elastic,
        y: gfx_motion::gestures::Elastic,
    ) -> Self {
        self.drag.elastic = [x, y];
        self
    }
    pub fn drag_snap_to_origin(mut self, axes: super::Drag) -> Self {
        self.drag.snap = axes;
        self
    }
    pub fn drag_transition(mut self, transition: super::DragTransition) -> Self {
        self.drag.transition = transition;
        self
    }
    pub fn drag_threshold(mut self, threshold: f64) -> Self {
        self.drag.threshold = threshold;
        self
    }
    pub fn new() -> Self {
        Self::default()
    }
    /// Native equivalent of initial=false: mount at the animate target and skip that transition.
    pub fn initially_target(mut self) -> Self {
        self.initial = None;
        self.initial_labels = None;
        self.initial_target = true;
        self
    }
    pub fn initial(mut self, initial: Visual) -> Self {
        self.initial_target = false;
        self.initial_labels = None;
        self.initial = Some(initial);
        self
    }
    /// Resolve the intrinsic width through native layout, then restore Auto after completion.
    pub fn width_auto(mut self) -> Self {
        self.auto_dimensions[0] = true;
        self.animate.0.remove(&Property::Width);
        self.animate_explicit = !self.labels.contains_key(&AnimationType::Animate);
        self
    }
    pub fn height_auto(mut self) -> Self {
        self.auto_dimensions[1] = true;
        self.animate.0.remove(&Property::Height);
        self.animate_explicit = !self.labels.contains_key(&AnimationType::Animate);
        self
    }
    pub fn animate(mut self, target: Visual) -> Self {
        for (index, property) in [Property::Width, Property::Height].into_iter().enumerate() {
            if target.0.contains_key(&property) {
                self.auto_dimensions[index] = false;
            }
        }
        self.animate_explicit = true;
        self.labels.remove(&AnimationType::Animate);
        self.animate = target;
        self
    }
    pub fn while_hover(self, target: Visual) -> Self {
        self.layer(AnimationType::Hover, target)
    }
    pub fn while_tap(self, target: Visual) -> Self {
        self.layer(AnimationType::Tap, target)
    }
    pub fn while_focus(self, target: Visual) -> Self {
        self.layer(AnimationType::Focus, target)
    }
    pub fn while_drag(self, target: Visual) -> Self {
        self.layer(AnimationType::Drag, target)
    }
    pub fn while_in_view(self, target: Visual) -> Self {
        self.layer(AnimationType::InView, target)
    }
    pub fn exit(self, target: Visual) -> Self {
        self.layer(AnimationType::Exit, target)
    }
    fn layer(mut self, kind: AnimationType, target: Visual) -> Self {
        self.labels.remove(&kind);
        self.layers.insert(kind, target);
        self
    }
    pub fn transition(mut self, transition: Transition) -> Self {
        self.transition = Some(transition);
        self
    }

    /// Select CSS interruption timing for single-iteration scalar tweens.
    /// Active reversals shorten the new duration using the previous eased progress.
    pub fn css_reversal(mut self, enabled: bool) -> Self {
        self.css_reversal = Some(enabled);
        self
    }

    /// Supply CSS reversal timing for a style-driven component while keeping explicit settings.
    pub fn with_default_css_reversal(mut self) -> Self {
        self.css_reversal.get_or_insert(true);
        self
    }
    pub fn property_transition(mut self, property: Property, transition: Transition) -> Self {
        self.property_transitions.insert(property, transition);
        self
    }
    pub fn layout(mut self, layout: Layout) -> Self {
        self.layout = layout;
        self
    }
    pub fn layout_id(mut self, id: impl Into<String>) -> Self {
        self.layout_id = Some(id.into());
        self
    }
    pub fn layout_group(mut self, group: &super::LayoutGroup) -> Self {
        self.layout_group = Some(group.clone());
        self
    }
    pub fn layout_dependency(mut self, dependency: u64) -> Self {
        self.layout_dependency = Some(dependency);
        self
    }
    pub fn crossfade(mut self, crossfade: bool) -> Self {
        self.crossfade = crossfade;
        self
    }
    pub(super) fn layout_mode(&self) -> Layout {
        if self.layout == Layout::None && self.layout_id.is_some() {
            Layout::PositionAndSize
        } else {
            self.layout
        }
    }
    pub fn variants(mut self, variants: super::Variants) -> Self {
        self.variants = variants;
        self.dynamic.clear();
        self
    }
    pub fn custom<T: std::any::Any>(mut self, data: T) -> Self {
        self.custom = Some(gfx_motion::variants::VariantData::new(data));
        self
    }
    pub fn variant_resolver(
        mut self,
        label: impl Into<String>,
        resolve: impl for<'a> Fn(
            gfx_motion::variants::VariantInputs<'a>,
        ) -> Result<Visual, gfx_motion::Error>
        + 'static,
    ) -> Self {
        let label = label.into();
        self.variants.remove(&label);
        self.dynamic
            .insert(label, gfx_motion::variants::VariantResolver::new(resolve));
        self
    }
    pub fn inherit(mut self, inherit: bool) -> Self {
        self.inherit = inherit;
        self
    }
    pub fn initial_variant(mut self, label: impl Into<String>) -> Self {
        self.initial_target = false;
        self.initial = None;
        self.initial_labels = Some(vec![label.into()]);
        self
    }
    pub fn variant_labels(
        mut self,
        kind: AnimationType,
        labels: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        if kind == AnimationType::Animate {
            self.auto_dimensions = [false; 2];
            self.animate = Visual::default();
            self.animate_explicit = false;
        } else {
            self.layers.remove(&kind);
        }
        self.labels
            .insert(kind, labels.into_iter().map(Into::into).collect());
        self
    }
    pub fn animate_variant(self, label: impl Into<String>) -> Self {
        self.variant_labels(AnimationType::Animate, [label])
    }
    pub fn while_hover_variant(self, label: impl Into<String>) -> Self {
        self.variant_labels(AnimationType::Hover, [label])
    }
    pub fn while_tap_variant(self, label: impl Into<String>) -> Self {
        self.variant_labels(AnimationType::Tap, [label])
    }
    pub fn while_focus_variant(self, label: impl Into<String>) -> Self {
        self.variant_labels(AnimationType::Focus, [label])
    }
    pub fn while_drag_variant(self, label: impl Into<String>) -> Self {
        self.variant_labels(AnimationType::Drag, [label])
    }
    pub fn while_in_view_variant(self, label: impl Into<String>) -> Self {
        self.variant_labels(AnimationType::InView, [label])
    }
    pub fn exit_variant(self, label: impl Into<String>) -> Self {
        self.variant_labels(AnimationType::Exit, [label])
    }
    pub(super) fn named(&self) -> bool {
        self.initial_target
            || !self.variants.is_empty()
            || !self.dynamic.is_empty()
            || !self.labels.is_empty()
            || self.initial_labels.is_some()
    }
    pub(super) fn controls_variants(&self) -> bool {
        !self.labels.is_empty() || self.initial_labels.is_some()
    }
}
