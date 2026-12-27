//! Configuration is prepared completely before replacing any live native track.
use super::{
    AnimationHandle, AnimationType, MotionProps, Property, Transition, Visual,
    css_reversal::CssTween,
};
use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    layout::LayoutTreeScope,
    var::{State, StateCell, WatchHandle},
};
use gfx_motion::variants::{VariantContext, VariantInputs, resolve_variants_with};
use peniko::kurbo::Affine;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

mod direct;
mod lifetime;
mod measurement;
mod orchestration;
mod resolve;
mod transaction;
pub(crate) use measurement::finish_measurements;

pub(super) const PROPERTIES: [Property; Property::ALL.len()] = Property::ALL;
const TRANSFORM_PROPERTIES: [Property; 5] = [
    Property::X,
    Property::Y,
    Property::ScaleX,
    Property::ScaleY,
    Property::Rotate,
];
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Values([f64; Property::ALL.len()]);
impl Default for Values {
    fn default() -> Self {
        Self(Property::ALL.map(Property::initial))
    }
}
impl Values {
    fn visual(self) -> Visual {
        Visual(
            PROPERTIES
                .into_iter()
                .map(|property| (property, self.get(property)))
                .collect(),
        )
    }
    fn index(property: Property) -> usize {
        property as usize
    }
    pub(super) fn get(self, property: Property) -> f64 {
        self.0[Self::index(property)]
    }
    pub(super) fn set(&mut self, property: Property, value: f64) {
        self.0[Self::index(property)] = value;
    }
    pub(super) fn transform(self, origin: (f64, f64)) -> Affine {
        Affine::translate((self.0[0], self.0[1]))
            * Affine::translate(origin)
            // Motion writes scale before rotate in its CSS transform list.
            * Affine::scale_non_uniform(self.0[2], self.0[3])
            * Affine::rotate((self.0[4] % 360.0).to_radians())
            * Affine::translate((-origin.0, -origin.1))
    }
}
#[derive(Clone)]
pub(super) struct Channel {
    pub(super) handle: AnimationHandle,
    target: f64,
    pub(super) transition: Transition,
    css_tween: Option<CssTween>,
}
#[derive(Clone, Copy, PartialEq)]
struct Declaration {
    value: f64,
    transition: Transition,
}
#[derive(Clone, Copy)]
struct Direct {
    key: u64,
    manual: bool,
    declaration: Declaration,
}
pub(super) struct PropsBinding {
    pub(super) source: State<MotionProps>,
    pub(super) revision: u64,
    pub(super) _watch: WatchHandle,
}

pub(super) struct Node {
    scope: LayoutTreeScope,
    pub(super) owner: ElementId,
    pub(super) presentation_slot: u32,
    pub(super) blur_slot: u32,
    alive: bool,
    configured: bool,
    initialized: bool,
    pub(super) mount_blocked: bool,
    revision: u64,
    measurement: Option<Box<measurement::Request>>,
    authored_auto: [bool; 2],
    auto_values: [Option<f64>; 2],
    auto_target: [bool; 2],
    ready_run: Option<(
        std::rc::Weak<RefCell<super::orchestration::Plan>>,
        AnimationType,
    )>,
    pending_commands: Vec<measurement::Command>,
    pub(super) setup_dirty: bool,
    base: Values,
    supported: BTreeSet<Property>,
    native_base: Visual,
    pub(super) initial_keys: BTreeSet<Property>,
    pub(super) mount_animate: Option<Visual>,
    direct_key: u64,
    direct: BTreeMap<Property, Direct>,
    declarations: BTreeMap<Property, Declaration>,
    animate_keys: BTreeSet<Property>,
    target_keys: BTreeSet<Property>,
    exit_keys: BTreeSet<Property>,
    pub(super) props: MotionProps,
    pub(super) props_binding: Option<Box<PropsBinding>>,
    pub(super) active: BTreeSet<AnimationType>,
    inherited: VariantContext,
    pub(in crate::motion) layer_values: BTreeMap<AnimationType, Visual>,
    pub(in crate::motion) suspended: BTreeMap<AnimationType, Visual>,
    pub(super) orchestration_dirty: BTreeSet<AnimationType>,
    pub(super) runs: BTreeMap<AnimationType, std::rc::Weak<RefCell<super::orchestration::Plan>>>,
    pub(super) values: StateCell<Values>,
    pub(in crate::motion) last_bounds: Option<peniko::kurbo::Rect>,
    pub(in crate::motion) geometry: Option<Rc<super::drag::Geometry>>,
    pub(super) channels: BTreeMap<Property, Channel>,
    pub(super) shared: Option<super::shared_layout::Membership>,
    subscription: Option<crate::var::Subscription>,
    pub(super) exit_group: Option<gfx_motion::presence::ExitGroup>,
}
struct ConfigSnapshot {
    revision: u64,
    owner: ElementId,
    props: MotionProps,
    inherited: VariantContext,
    active: BTreeSet<AnimationType>,
    initialized: bool,
    mount_blocked: bool,
    pub(in crate::motion) suspended: BTreeMap<AnimationType, Visual>,
    values: Values,
    channels: BTreeMap<Property, Channel>,
    base: Values,
    direct: BTreeMap<Property, Direct>,
    initial_keys: BTreeSet<Property>,
    previous_target_keys: BTreeSet<Property>,
    auto_values: [Option<f64>; 2],
}
pub(super) fn validate_visual(visual: &Visual) -> anyhow::Result<()> {
    visual.validate()?;
    for (property, value) in &visual.0 {
        anyhow::ensure!(
            *property == Property::Rotate || (*value as f32).is_finite(),
            "native motion value is not representable: {property:?}"
        );
    }
    Ok(())
}
impl Node {
    fn has_authored_stacking_effect(&self) -> bool {
        // A declared foreground filter establishes a stacking context even at zero radius.
        TRANSFORM_PROPERTIES
            .into_iter()
            .chain([Property::Blur])
            .any(|property| {
                self.target_keys.contains(&property) || self.initial_keys.contains(&property)
            })
    }

    pub(super) fn isolates_foreground(&self) -> bool {
        self.has_authored_stacking_effect() || {
            let values = self.values.get_val();
            TRANSFORM_PROPERTIES
                .into_iter()
                .any(|property| values.get(property) != property.initial())
        }
    }

    pub(in crate::motion) fn is_live_in(&self, scope: &LayoutTreeScope) -> bool {
        self.alive && &self.scope == scope
    }
    fn changed(&mut self) {
        self.revision = self
            .revision
            .checked_add(1)
            .expect("motion configuration generation exhausted");
    }
    fn restore_pending_revision(&mut self) {
        let restored = self.measurement.as_ref().is_some_and(|request| {
            request.target.snapshot.active == self.active_for(&request.target.snapshot.props)
                && request.target.snapshot.inherited == self.inherited
        });
        // Rejected feedback/inheritance rolls back logical state, not the prior measurement.
        // Keep its generation valid without resolving the accepted target a second time.
        if restored {
            self.measurement
                .as_mut()
                .expect("restored request")
                .target
                .snapshot
                .revision = self.revision;
        }
    }
    fn snapshot(&self, props: Option<MotionProps>) -> ConfigSnapshot {
        let props = props.unwrap_or_else(|| {
            self.measurement.as_ref().map_or_else(
                || self.props.clone(),
                |request| request.target.snapshot.props.clone(),
            )
        });
        let initial_keys = if props.initial == self.props.initial
            && props.initial_labels == self.props.initial_labels
            && props.initial_target == self.props.initial_target
        {
            self.initial_keys.clone()
        } else {
            Default::default()
        };
        ConfigSnapshot {
            revision: self.revision,
            owner: self.owner,
            active: self.active_for(&props),
            props,
            inherited: self.inherited.clone(),
            initialized: self.initialized,
            mount_blocked: self.mount_blocked,
            suspended: self.suspended.clone(),
            values: self.values.get_val(),
            channels: self.channels.clone(),
            base: self.base,
            direct: self.direct.clone(),
            initial_keys,
            previous_target_keys: self.target_keys.clone(),
            auto_values: self.auto_values,
        }
    }
    fn active_for(&self, props: &MotionProps) -> BTreeSet<AnimationType> {
        // Retire a removed physical feedback declaration inside the same target transaction.
        // A second set_active pass would execute user resolvers again after accepting props.
        self.active
            .iter()
            .copied()
            .filter(|kind| {
                !matches!(
                    kind,
                    AnimationType::Hover
                        | AnimationType::Focus
                        | AnimationType::Tap
                        | AnimationType::Drag
                        | AnimationType::InView
                ) || !(self.props.layers.contains_key(kind) || self.props.labels.contains_key(kind))
                    || props.layers.contains_key(kind)
                    || props.labels.contains_key(kind)
            })
            .collect()
    }
    pub(super) fn validate(&self, ctx: &BuildContext<'_>) -> anyhow::Result<()> {
        anyhow::ensure!(self.alive, "motion owner was removed");
        anyhow::ensure!(
            &self.scope == ctx.tree.scope(),
            "motion owner belongs to another window"
        );
        ctx.validate_owner(self.owner)
    }
    fn animating(&self) -> bool {
        self.channels.values().any(|channel| {
            channel.handle.has_pending()
                || channel.handle.state() == Some(gfx_motion::PlaybackState::Running)
        })
    }
}
#[derive(Clone)]
pub struct MotionController(pub(super) Rc<RefCell<Node>>);
impl MotionController {
    pub(super) fn new<W: Widget + crate::layout::StyleExt>(
        view: &W,
        ctx: &mut BuildContext<'_>,
    ) -> anyhow::Result<Self> {
        let native = super::native_style::base(view, ctx)?;
        let mut initial = Values::default();
        for (property, value) in &native.0 {
            initial.set(*property, *value);
        }
        let mut supported: BTreeSet<_> = native.0.keys().copied().collect();
        supported.extend(PROPERTIES[..6].iter().copied());
        supported.insert(Property::Blur);
        let values = StateCell::new(initial);
        let owner = view.id();
        let registry = super::registry::Registry::get(ctx);
        let presentation_slot = registry.allocate_slot();
        let subscription = view.get_base().motion_subscription(owner, &values);
        let node = Rc::new(RefCell::new(Node {
            scope: ctx.tree.scope().clone(),
            owner,
            presentation_slot,
            blur_slot: registry.allocate_slot(),
            alive: true,
            configured: false,
            initialized: false,
            mount_blocked: false,
            revision: 0,
            measurement: None,
            authored_auto: [false; 2],
            auto_values: [None; 2],
            auto_target: [false; 2],
            ready_run: None,
            pending_commands: Vec::new(),
            setup_dirty: false,
            base: initial,
            supported,
            native_base: native,
            initial_keys: Default::default(),
            mount_animate: None,
            direct_key: 0,
            direct: Default::default(),
            declarations: Default::default(),
            animate_keys: Default::default(),
            target_keys: Default::default(),
            exit_keys: Default::default(),
            props: Default::default(),
            props_binding: None,
            active: BTreeSet::new(),
            inherited: Default::default(),
            layer_values: Default::default(),
            suspended: Default::default(),
            orchestration_dirty: Default::default(),
            runs: Default::default(),
            values,
            last_bounds: None,
            geometry: None,
            channels: BTreeMap::new(),
            shared: None,
            subscription: Some(subscription),
            exit_group: None,
        }));
        registry.insert(owner, &node);
        let retirement = lifetime::Retirement::new(&node, &registry, owner);
        ctx.on_unmount(owner, move |_| {
            drop(retirement);
            Ok(())
        })?;
        Ok(Self(node))
    }
    pub(super) fn validate_target(&self, visual: &Visual) -> anyhow::Result<()> {
        validate_visual(visual)?;
        let node = self.0.borrow();
        for property in visual.0.keys() {
            anyhow::ensure!(
                node.supported.contains(property),
                "unsupported native motion property: {property:?}"
            );
        }
        Ok(())
    }
    pub(super) fn sync_base(&self, native: Visual) {
        let mut node = self.0.borrow_mut();
        if node.measurement.is_some() {
            return;
        }
        let mut values = node.values.get_val();
        let mut changed = false;
        node.native_base.0.extend(native.0);
        for property in PROPERTIES {
            let Some(value) = node.native_base.0.get(&property).copied() else {
                continue;
            };
            if node.base.get(property) != value {
                node.base.set(property, value);
                changed = true;
            }
            let owned = node.target_keys.contains(&property)
                || node.initial_keys.contains(&property)
                || node
                    .mount_animate
                    .as_ref()
                    .is_some_and(|visual| visual.0.contains_key(&property))
                || node.channels.get(&property).is_some_and(|channel| {
                    channel.handle.has_pending()
                        || channel.handle.current().is_some_and(|sample| !sample.done)
                });
            if !node.initialized || !owned {
                values.set(property, value);
            }
        }
        if changed {
            node.changed();
        }
        node.values.set_if_changed(values);
    }
    pub(super) fn native_visual(&self) -> Visual {
        let node = self.0.borrow();
        self.native_visual_inner(&node)
    }
    fn native_visual_inner(&self, node: &Node) -> Visual {
        let values = node.values.get_val();
        let mut keys = node.target_keys.clone();
        keys.extend(node.initial_keys.iter().copied());
        keys.extend(
            node.mount_animate
                .iter()
                .flat_map(|visual| visual.0.keys().copied()),
        );
        keys.extend(
            node.channels
                .iter()
                .filter(|(_, channel)| {
                    channel.handle.has_pending()
                        || channel.handle.current().is_some_and(|sample| !sample.done)
                })
                .map(|(property, _)| *property),
        );
        Visual(
            keys.into_iter()
                .filter(|property| !PROPERTIES[..6].contains(property))
                .filter(|property| {
                    !measurement::DIMENSIONS
                        .into_iter()
                        .enumerate()
                        .any(|(index, dimension)| *property == dimension && node.auto_idle(index))
                })
                .map(|property| (property, values.get(property)))
                .collect(),
        )
    }
    fn command(
        &self,
        command: impl Fn(&AnimationHandle) -> Result<(), gfx_motion::Error>,
    ) -> anyhow::Result<()> {
        let node = self.0.borrow();
        anyhow::ensure!(node.alive, "motion owner was removed");
        for channel in node.channels.values() {
            command(&channel.handle)?;
        }
        Ok(())
    }
    pub fn pause(&self) -> anyhow::Result<()> {
        self.queue_pending(measurement::Command::Pause);
        self.command(AnimationHandle::pause)
    }
    pub fn play(&self) -> anyhow::Result<()> {
        self.queue_pending(measurement::Command::Play);
        self.command(AnimationHandle::play)
    }
    pub fn complete(&self) -> anyhow::Result<()> {
        self.queue_pending(measurement::Command::Complete);
        self.command(AnimationHandle::complete)
    }
    pub fn seek(&self, time_ms: f64) -> anyhow::Result<()> {
        anyhow::ensure!(time_ms.is_finite(), "non-finite seek time");
        self.queue_pending(measurement::Command::Seek(time_ms));
        self.command(|handle| handle.seek(time_ms))
    }
    pub fn is_alive(&self) -> bool {
        self.0.borrow().alive
    }
    pub fn is_animating(&self) -> bool {
        self.0.borrow().animating()
    }
    pub(super) fn exit_animating(&self) -> bool {
        let node = self.0.borrow();
        if node
            .runs
            .get(&AnimationType::Exit)
            .and_then(std::rc::Weak::upgrade)
            .is_some_and(|run| run.borrow().status() == gfx_motion::CompletionStatus::Pending)
        {
            return true;
        }
        node.exit_keys
            .iter()
            .filter_map(|property| node.channels.get(property))
            .any(|channel| {
                // Pausing removes frame work, not the pending exit join. The last accepted
                // terminal sample also prevents a failed final output from releasing a subtree.
                channel.handle.has_pending()
                    || channel.handle.current().is_some_and(|sample| !sample.done)
                        && matches!(
                            channel.handle.state(),
                            Some(
                                gfx_motion::PlaybackState::Idle
                                    | gfx_motion::PlaybackState::Running
                                    | gfx_motion::PlaybackState::Paused
                                    | gfx_motion::PlaybackState::Finished
                            )
                        )
            })
    }
    pub fn current(&self, property: Property) -> anyhow::Result<f64> {
        anyhow::ensure!(
            self.0.borrow().supported.contains(&property),
            "unsupported native motion property: {property:?}"
        );
        Ok(self.0.borrow().values.get_val().get(property))
    }
    pub fn set_active(
        &self,
        ctx: &mut BuildContext<'_>,
        kind: AnimationType,
        active: bool,
    ) -> anyhow::Result<()> {
        let orchestrated = super::registry::Registry::get(ctx).orchestrated(ctx, self)?;
        let revision = {
            let mut node = self.0.borrow_mut();
            node.validate(ctx)?;
            if node.active.contains(&kind) == active {
                return Ok(());
            }
            if active {
                node.active.insert(kind);
            } else {
                node.active.remove(&kind);
            }
            node.changed();
            if orchestrated {
                node.orchestration_dirty.insert(kind);
                ctx.redraw_signal.set(true);
                return Ok(());
            }
            if !node.configured && node.props.named() {
                ctx.redraw_signal.set(true);
                return Ok(());
            }
            node.revision
        };
        if let Err(error) = self.apply(ctx, None) {
            let mut node = self.0.borrow_mut();
            if node.revision != revision {
                return Err(error);
            }
            if active {
                node.active.remove(&kind);
            } else {
                node.active.insert(kind);
            }
            node.changed();
            node.restore_pending_revision();
            return Err(error);
        }
        // A label-only parent can change descendants without owning an animated property.
        ctx.redraw_signal.set(true);
        Ok(())
    }
    pub(super) fn matches(&self, props: &MotionProps) -> bool {
        let node = self.0.borrow();
        if let Some(request) = &node.measurement {
            return request.target.snapshot.revision == node.revision
                && &request.target.snapshot.props == props;
        }
        node.configured
            && &node.props == props
            && node
                .channels
                .values()
                .all(|channel| channel.handle.is_alive())
    }
    pub(super) fn configure(
        &self,
        ctx: &mut BuildContext<'_>,
        props: MotionProps,
    ) -> anyhow::Result<()> {
        let orchestrated = props.orchestration.is_some()
            || super::registry::Registry::get(ctx).orchestrated(ctx, self)?;
        if orchestrated {
            let retired = {
                let mut node = self.0.borrow_mut();
                node.validate(ctx)?;
                node.active = node.active_for(&props);
                let retired = std::mem::replace(&mut node.props, props);
                node.orchestration_dirty.insert(AnimationType::Animate);
                let active = node.active.clone();
                node.orchestration_dirty.extend(active);
                node.changed();
                retired
            };
            drop(retired);
            ctx.redraw_signal.set(true);
            return Ok(());
        }
        let mut props = Some(props);
        let retired = {
            let mut node = self.0.borrow_mut();
            node.validate(ctx)?;
            if !node.configured && props.as_ref().expect("incoming descriptor").named() {
                // Native ancestry is committed after candidate construction. Resolve inherited
                // initial/animate labels in preparation, before the first exposed frame.
                node.active = node.active_for(props.as_ref().expect("incoming descriptor"));
                let retired =
                    std::mem::replace(&mut node.props, props.take().expect("incoming descriptor"));
                node.changed();
                Some(retired)
            } else {
                None
            }
        };
        if let Some(retired) = retired {
            ctx.redraw_signal.set(true);
            drop(retired);
            return Ok(());
        }
        self.apply(ctx, props)
    }
    pub(super) fn sync_variants(
        &self,
        ctx: &mut BuildContext<'_>,
        inherited: VariantContext,
    ) -> anyhow::Result<()> {
        let (previous, revision) = {
            let mut node = self.0.borrow_mut();
            node.validate(ctx)?;
            if (node.configured || node.measurement.is_some()) && node.inherited == inherited {
                return Ok(());
            }
            let previous = std::mem::replace(&mut node.inherited, inherited);
            node.changed();
            (previous, node.revision)
        };
        if let Err(error) = self.apply(ctx, None) {
            let mut node = self.0.borrow_mut();
            if node.revision == revision {
                node.inherited = previous;
                node.changed();
                node.restore_pending_revision();
            }
            return Err(error);
        }
        Ok(())
    }
    fn apply(&self, ctx: &mut BuildContext<'_>, props: Option<MotionProps>) -> anyhow::Result<()> {
        self.apply_with(ctx, props, None).map(|_| ())
    }
    fn apply_with(
        &self,
        ctx: &mut BuildContext<'_>,
        props: Option<MotionProps>,
        activation: Option<orchestration::Activation>,
    ) -> anyhow::Result<bool> {
        if self.pending_matches(props.as_ref(), activation.as_ref()) {
            return Ok(false);
        }
        let target = transaction::Target::resolve(self, ctx, props, activation)?;
        if self.defer_measurement(ctx, target)? {
            Ok(false)
        } else {
            Ok(true)
        }
    }
}
