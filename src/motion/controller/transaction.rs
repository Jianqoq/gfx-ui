//! Resolve targets independently from their native generator preparation and commit.
use super::*;
pub(super) struct Target {
    pub(super) snapshot: ConfigSnapshot,
    pub(super) replace_props: bool,
    pub(super) activation: Option<orchestration::Activation>,
    pub(super) values: Values,
    pub(super) base: Values,
    pub(super) initial_keys: BTreeSet<Property>,
    pub(super) blocked: bool,
    pub(super) layers: BTreeMap<AnimationType, Visual>,
    pub(super) forced: BTreeSet<Property>,
    pub(super) target: Visual,
    pub(super) exit_keys: BTreeSet<Property>,
    pub(super) animate_keys: BTreeSet<Property>,
}
pub(super) struct Prepared {
    updates: Vec<ChannelUpdate>,
    declarations: BTreeMap<Property, Declaration>,
    released: Vec<Property>,
    settled: Vec<Property>,
}

struct ChannelUpdate {
    property: Property,
    declaration: Declaration,
    playback: gfx_motion::Playback,
    css_tween: Option<CssTween>,
}
impl Target {
    pub(super) fn resolve(
        control: &MotionController,
        ctx: &mut BuildContext<'_>,
        props: Option<MotionProps>,
        activation: Option<orchestration::Activation>,
    ) -> anyhow::Result<Self> {
        // Resolve/prepare against an immutable snapshot. User variant resolvers can read
        // the live controller; no callback runs under its mutable configuration borrow.
        let replace_props = props.is_some()
            || control
                .0
                .borrow()
                .measurement
                .as_ref()
                .is_some_and(|request| request.target.replace_props);
        let snapshot = {
            let node = control.0.borrow();
            node.validate(ctx)?;
            node.snapshot(props)
        };
        let incoming = &snapshot.props;
        let mut initial_keys = snapshot.initial_keys.clone();
        let (mut values, mut base) = (snapshot.values, snapshot.base);
        let (channels, inherited) = (&snapshot.channels, &snapshot.inherited);
        let current = values.visual();
        let velocity = Visual(
            channels
                .iter()
                .filter_map(|(property, channel)| {
                    channel
                        .handle
                        .current()
                        .map(|sample| (*property, sample.velocity))
                })
                .collect(),
        );
        let inputs = VariantInputs {
            custom: incoming.custom.as_ref(),
            current: &current,
            velocity: &velocity,
        };
        let blocked = snapshot.mount_blocked
            || !snapshot.initialized && MotionController::blocks_initial(incoming, inherited);
        let mut mount_animate = None;
        if !snapshot.initialized {
            let initial = MotionController::initial(incoming, inherited, inputs)?;
            if blocked {
                mount_animate = Some(initial.clone());
            }
            control.validate_target(&initial)?;
            initial_keys = if blocked {
                Default::default()
            } else {
                initial.0.keys().copied().collect()
            };
            for (property, value) in &initial.0 {
                values.set(*property, *value);
            }
            base = values;
        }
        // Initial visual state precedes animate resolution in Motion. Keep the live node
        // transactional, but expose that locally prepared initial snapshot to user resolvers.
        let current = values.visual();
        let inputs = VariantInputs {
            current: &current,
            ..inputs
        };
        let mut held = snapshot.suspended.clone();
        if let Some(initial) = mount_animate {
            held.insert(AnimationType::Animate, initial);
        }
        if let Some(activation) = &activation {
            held.insert(activation.kind, activation.layer.clone());
        }
        let mut layers =
            MotionController::resolve_layers(incoming, inherited, &snapshot.active, inputs, &held)?;
        for (index, property) in measurement::DIMENSIONS.into_iter().enumerate() {
            if incoming.auto_dimensions[index] {
                layers.entry(AnimationType::Animate).or_default().0.insert(
                    property,
                    snapshot.auto_values[index].unwrap_or(values.get(property)),
                );
            }
        }
        let forced: BTreeSet<_> = activation
            .as_ref()
            .map(|activation| {
                let previous = control
                    .0
                    .borrow()
                    .layer_values
                    .get(&activation.kind)
                    .cloned()
                    .unwrap_or_default();
                previous
                    .0
                    .keys()
                    .chain(activation.layer.0.keys())
                    .copied()
                    .filter(|property| {
                        !layers.iter().any(|(kind, layer)| {
                            *kind > activation.kind && layer.0.contains_key(property)
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (target, exit_keys, animate_keys) = MotionController::merge_layers(&layers);
        control.validate_target(&target)?;
        if blocked {
            for (property, value) in &target.0 {
                values.set(*property, *value);
            }
        }
        Ok(Self {
            snapshot,
            replace_props,
            activation,
            values,
            base,
            initial_keys,
            blocked,
            layers,
            forced,
            target,
            exit_keys,
            animate_keys,
        })
    }
    pub(super) fn prepare(&self) -> anyhow::Result<Prepared> {
        let Self {
            snapshot,
            replace_props,
            activation,
            values,
            base,
            initial_keys: _,
            blocked,
            layers: _,
            forced,
            target,
            exit_keys: _,
            animate_keys: _,
        } = self;
        let incoming = &snapshot.props;
        let inherited = &snapshot.inherited;
        let channels = &snapshot.channels;
        let keys: BTreeSet<_> = target
            .0
            .keys()
            .chain(channels.keys())
            // Finished no-op channels may be retired. Declaration ownership, rather than
            // driver presence, determines which removed properties return to their base.
            .chain(snapshot.previous_target_keys.iter())
            .chain(snapshot.direct.keys())
            .copied()
            .collect();
        let mut updates = Vec::new();
        let mut settled = Vec::new();
        let mut declarations = BTreeMap::new();
        for property in PROPERTIES {
            let to = target
                .0
                .get(&property)
                .copied()
                .unwrap_or_else(|| base.get(property));
            declarations.insert(
                property,
                Declaration {
                    value: to,
                    transition: incoming
                        .transition_for(property, values.get(property), to)
                        .with_inherited_delay(if forced.contains(&property) {
                            activation.as_ref().map_or(0.0, |a| a.delay)
                        } else {
                            0.0
                        })?,
                },
            );
        }
        let exiting = snapshot.active.contains(&AnimationType::Exit)
            || inherited.active.contains(&AnimationType::Exit);
        let mut released = Vec::new();
        for property in keys {
            // Gesture removal falls back to the authored initial base, rather than a
            // built-in zero/one default that discards the component's resting position.
            let declaration = declarations[&property];
            let Declaration {
                value: to,
                transition,
            } = declaration;
            let previous = channels.get(&property);
            let css_eligible = incoming.css_reversal == Some(true)
                && !forced.contains(&property)
                && CssTween::eligible(transition);
            if let Some(direct) = snapshot.direct.get(&property) {
                let unchanged = direct.declaration == declarations[&property];
                if !exiting && (unchanged || direct.manual && !*replace_props) {
                    continue;
                }
                released.push(property);
            }
            if !forced.contains(&property)
                && previous.is_some_and(|channel| {
                    channel.handle.is_alive()
                        && channel.target == to
                        && (channel.transition == transition
                            || css_eligible && channel.css_tween.is_some())
                })
            {
                continue;
            }
            if *blocked {
                settled.push(property);
                continue;
            }
            let from = values.get(property);
            let active = previous.is_some_and(|channel| {
                channel.handle.has_pending()
                    || channel.handle.completion().is_some_and(|token| {
                        token.status() == gfx_motion::CompletionStatus::Pending
                    })
            });
            let explicit_velocity = matches!(transition.animation,gfx_motion::transition::Animation::Spring(options) if options.velocity!=0.0);
            // Match animateTarget: a settled equal value is a no-op, while explicit velocity
            // still starts a spring. The old channel-presence check inverted both cases.
            if from == to && (css_eligible || !active && !explicit_velocity) {
                settled.push(property);
                continue;
            }
            // Duration probing can fail too. Keep the prepared Playback so validation
            // is atomic across properties and never repeats when registering the tracks.
            let sample = previous.and_then(|channel| channel.handle.current());
            let velocity = sample.map_or(0.0, |sample| sample.velocity);
            let css_tween = css_eligible.then(|| {
                let old = previous
                    .and_then(|channel| Some((channel.css_tween?, channel.target, sample?)));
                CssTween::retarget(from, to, old)
            });
            let effective = css_tween.map_or(transition, |css| css.transition(transition));
            let playback = effective.prepare(from, to, velocity)?;
            updates.push(ChannelUpdate {
                property,
                declaration,
                playback,
                css_tween,
            });
        }
        Ok(Prepared {
            updates,
            declarations,
            released,
            settled,
        })
    }
    pub(super) fn commit(
        self,
        control: &MotionController,
        ctx: &mut BuildContext<'_>,
    ) -> anyhow::Result<()> {
        let prepared = self.prepare()?;
        self.commit_prepared(control, ctx, prepared)
    }
    pub(super) fn commit_prepared(
        self,
        control: &MotionController,
        ctx: &mut BuildContext<'_>,
        prepared: Prepared,
    ) -> anyhow::Result<()> {
        let Self {
            snapshot,
            replace_props,
            activation: _,
            values,
            base,
            initial_keys,
            blocked,
            layers,
            forced,
            target,
            exit_keys,
            animate_keys,
        } = self;
        let Prepared {
            updates,
            declarations,
            released,
            settled,
        } = prepared;
        let mut retired_props = None;
        let mut node = control.0.borrow_mut();
        node.validate(ctx)?;
        anyhow::ensure!(
            node.revision == snapshot.revision,
            "motion configuration changed during variant resolution"
        );
        let had_authored_stacking_effect = node.has_authored_stacking_effect();
        let redraw = ctx.redraw_signal.clone();
        let mut motion = if updates.is_empty() {
            None
        } else {
            Some(ctx.motion(snapshot.owner)?)
        };
        node.auto_target = measurement::DIMENSIONS.map(|property| {
            let index = usize::from(property == Property::Height);
            snapshot.props.auto_dimensions[index]
                && !layers.iter().any(|(kind, layer)| {
                    *kind > AnimationType::Animate && layer.0.contains_key(&property)
                })
        });
        if replace_props {
            node.active = snapshot.active;
            retired_props = Some(std::mem::replace(&mut node.props, snapshot.props));
        }
        node.configured = true;
        node.initialized = true;
        node.mount_blocked = blocked;
        node.initial_keys = initial_keys;
        node.layer_values = layers;
        node.base = base;
        node.declarations = declarations;
        node.animate_keys = animate_keys;
        node.target_keys = target.0.keys().copied().collect();
        if had_authored_stacking_effect != node.has_authored_stacking_effect() {
            // Identity transforms and filters can change stacking at unchanged sampled values.
            redraw.set(true);
        }
        for property in released {
            node.direct.remove(&property);
        }
        node.exit_keys = exit_keys;
        node.changed();
        node.values.set_if_changed(values);
        for property in settled {
            if let Some(channel) = node.channels.remove(&property) {
                channel.handle.retire();
            }
        }
        for ChannelUpdate {
            property,
            declaration,
            playback,
            css_tween,
        } in updates
        {
            let Declaration {
                value: to,
                transition,
            } = declaration;
            if let Some(channel) = node.channels.get_mut(&property) {
                if !forced.contains(&property)
                    && channel.handle.is_alive()
                    && channel.transition == transition
                    && matches!(
                        transition.animation,
                        gfx_motion::transition::Animation::Spring(_)
                    )
                {
                    channel.handle.retarget(to)?;
                    channel.target = to;
                    continue;
                }
                channel.handle.retire();
            }
            let output = node.values.clone();
            let handle = motion
                .as_mut()
                .expect("prepared update has a scope")
                .register_playback(
                    playback,
                    move |sample, _| {
                        if property != Property::Rotate && !(sample.value as f32).is_finite() {
                            return Err(gfx_motion::Error::NonFinite);
                        }
                        let mut values = output.get_val();
                        values.set(property, sample.value);
                        output.set_if_changed(values);
                        Ok(())
                    },
                    Some(Box::new({
                        let redraw = redraw.clone();
                        move || redraw.set(true)
                    })),
                )?;
            node.channels.insert(
                property,
                Channel {
                    handle,
                    target: to,
                    transition,
                    css_tween,
                },
            );
        }
        drop(node);
        drop(retired_props);
        Ok(())
    }
}
