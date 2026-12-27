use super::*;

impl DragState {
    pub(super) fn prepare<W: Widget>(
        &mut self,
        view: &W,
        ctx: &mut BuildContext<'_>,
        control: &MotionController,
        visible: bool,
    ) -> anyhow::Result<()> {
        if !visible
            || !view.interaction_handle().is_enabled()
            || control.0.borrow().active.contains(&AnimationType::Exit)
        {
            let mut raw = self.raw.borrow_mut();
            // Availability changes take precedence over input queued in the previous
            // domain. Cancel an accepted session without replaying a late start/move.
            raw.queue.clear();
            raw.tracking = false;
            self.transition = None;
            if self.session.is_some() {
                let (point, time) = (raw.last, raw.time());
                raw.push(Input::End {
                    point,
                    time,
                    cancelled: true,
                });
            }
        }
        let inputs = self.raw.borrow_mut().queue.drain(..).collect::<Vec<_>>();
        for input in inputs {
            let inverse = self.raw.borrow().inverse;
            let map = |point: Point| {
                let p = inverse * peniko::kurbo::Point::new(point.x, point.y);
                Point::new(p.x, p.y)
            };
            match input {
                Input::Start {
                    point,
                    time,
                    drag,
                    options,
                    snap_to_cursor,
                } => {
                    self.transition = None;
                    if drag {
                        control.stop_axes(options.axes.axes())?;
                    }
                    let mut options = *options;
                    options.constraints = self.raw.borrow().options.constraints;
                    let key = if drag && snap_to_cursor {
                        let center = self.raw.borrow().center;
                        let key = control.claim_axes(ctx, options.axes.axes())?;
                        let values = options
                            .axes
                            .axes()
                            .iter()
                            .map(|property| {
                                (
                                    *property,
                                    if *property == Property::X {
                                        point.x - center.x
                                    } else {
                                        point.y - center.y
                                    },
                                )
                            })
                            .collect::<Vec<_>>();
                        control.write_axes(ctx, key, &values)?;
                        Some(key)
                    } else {
                        None
                    };
                    let pan = PanSession::new(point, time, options.threshold)?;
                    self.session = Some(Session {
                        pan,
                        drag,
                        key,
                        origin: Point::ZERO,
                        direction: None,
                        options,
                        lease: None,
                    });
                    self.emit(
                        ctx,
                        false,
                        event(
                            PanPhase::SessionStart,
                            PanInfo {
                                point,
                                delta: Point::ZERO,
                                offset: Point::ZERO,
                                velocity: Point::ZERO,
                            },
                            false,
                            None,
                        ),
                    )?;
                }
                Input::Move { point, time } => {
                    let Some(mut session) = self.session.take() else {
                        continue;
                    };
                    let options = session.options.clone();
                    if let Some(update) = session.pan.update(map(point), time)? {
                        let info = update.info;
                        if update.started {
                            self.emit(ctx, false, event(PanPhase::Start, info, false, None))?;
                            if session.drag && !options.propagation {
                                session.lease = self.registry.acquire(options.axes);
                                session.drag = session.lease.is_some();
                                if let Some(lease) = &session.lease {
                                    self.raw.borrow_mut().lock = Rc::downgrade(lease);
                                }
                            }
                            if session.drag {
                                session.origin = Point::new(
                                    control.current(Property::X)?,
                                    control.current(Property::Y)?,
                                );
                                if session.key.is_none() {
                                    session.key =
                                        Some(control.claim_axes(ctx, options.axes.axes())?);
                                }
                                control.set_active(ctx, AnimationType::Drag, true)?;
                                self.emit(ctx, true, event(PanPhase::Start, info, false, None))?;
                            }
                        }
                        let mut direction_ready = true;
                        if session.drag && options.direction_lock && session.direction.is_none() {
                            session.direction = DragAxis::lock(info.offset, 10.0)?;
                            direction_ready = session.direction.is_some();
                            if direction_ready {
                                self.emit(
                                    ctx,
                                    true,
                                    event(PanPhase::DirectionLock, info, false, session.direction),
                                )?;
                            }
                        }
                        if session.drag && direction_ready {
                            let mut values = Vec::new();
                            for &property in options.axes.axes() {
                                if session.direction.is_some_and(|axis| {
                                    (axis == DragAxis::X) != (property == Property::X)
                                }) {
                                    continue;
                                }
                                let (origin, offset, bounds, elastic) = if property == Property::X {
                                    (
                                        session.origin.x,
                                        info.offset.x,
                                        options.constraints.x,
                                        options.elastic[0],
                                    )
                                } else {
                                    (
                                        session.origin.y,
                                        info.offset.y,
                                        options.constraints.y,
                                        options.elastic[1],
                                    )
                                };
                                values.push((property, bounds.apply(origin + offset, elastic)?));
                            }
                            if !control.write_axes(
                                ctx,
                                session.key.expect("started drag has axes"),
                                &values,
                            )? {
                                session.drag = false;
                                control.set_active(ctx, AnimationType::Drag, false)?;
                                control.release_axes(
                                    ctx,
                                    session.key.unwrap(),
                                    options.axes.axes().iter().map(|p| (*p, None)).collect(),
                                )?;
                            }
                            if session.drag {
                                self.emit(
                                    ctx,
                                    true,
                                    event(PanPhase::Move, info, false, session.direction),
                                )?;
                            }
                        }
                        self.emit(
                            ctx,
                            false,
                            event(PanPhase::Move, info, false, session.direction),
                        )?;
                    }
                    self.session = Some(session);
                }
                Input::End {
                    point,
                    time,
                    cancelled,
                } => {
                    let Some(mut session) = self.session.take() else {
                        continue;
                    };
                    let options = session.options.clone();
                    drop(session.lease.take());
                    let end = session.pan.finish(map(point), time, cancelled)?;
                    if let Some(info) = end.info {
                        if end.started {
                            self.emit(
                                ctx,
                                false,
                                event(PanPhase::End, info, cancelled, session.direction),
                            )?;
                        }
                        if session.drag
                            && let Some(key) = session.key
                        {
                            control.set_active(ctx, AnimationType::Drag, false)?;
                            let mut release = Vec::new();
                            for &property in options.axes.axes() {
                                let selected = !session.direction.is_some_and(|axis| {
                                    (axis == DragAxis::X) != (property == Property::X)
                                });
                                let velocity = if property == Property::X {
                                    info.velocity.x
                                } else {
                                    info.velocity.y
                                };
                                let inertia = if selected {
                                    Some(options.inertia(
                                        property,
                                        control.current(property)?,
                                        velocity,
                                        cancelled,
                                    )?)
                                } else {
                                    None
                                };
                                release.push((property, inertia));
                            }
                            control.release_axes(ctx, key, release)?;
                            let event = event(PanPhase::End, info, cancelled, session.direction);
                            self.transition = Some((
                                key,
                                options.axes,
                                PanEvent {
                                    phase: PanPhase::TransitionEnd,
                                    ..event
                                },
                            ));
                            self.emit(ctx, true, event)?;
                        }
                        self.emit(
                            ctx,
                            false,
                            event(PanPhase::SessionEnd, info, cancelled, session.direction),
                        )?;
                    }
                }
            }
        }
        if let Some((key, axes, event)) = self.transition {
            // Completion joins this drag's axes, not unrelated repeating visual tracks.
            match control.drag_settled(key, axes.axes()) {
                Some(true) => {
                    self.transition = None;
                    self.emit(ctx, true, event)?;
                }
                None => self.transition = None,
                Some(false) => {}
            }
        }
        Ok(())
    }
}
