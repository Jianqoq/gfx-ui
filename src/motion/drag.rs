//! Native pointer gestures write the same translation channels as declarative Motion.
mod constraint;
mod input;
pub(super) mod options;
pub(super) mod registry;
mod session;
use super::{AnimationType, MotionController, Property};
use crate::{
    build::{BuildContext, Widget},
    input::MouseButton,
    interaction::{PointerButtonChange, PointerButtonObserver, PointerObserver},
};
pub use constraint::DragConstraintRef;
pub(super) use constraint::Geometry;
use gfx_motion::gestures::{DragAxis, PanInfo, PanSession, Point};
pub use input::{DragControls, DragStartOptions};
use input::{Handler, Input, Raw, event};
pub use options::{Drag, DragTargetModifier, DragTransition};
use peniko::kurbo::Affine;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanPhase {
    SessionStart,
    Start,
    Move,
    End,
    SessionEnd,
    DirectionLock,
    TransitionEnd,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanEvent {
    pub phase: PanPhase,
    pub info: PanInfo,
    pub cancelled: bool,
    pub direction: Option<DragAxis>,
}
struct Session {
    pan: PanSession,
    drag: bool,
    key: Option<u64>,
    origin: Point,
    direction: Option<DragAxis>,
    options: options::Options,
    lease: Option<Rc<std::cell::Cell<bool>>>,
}
pub(super) struct DragState {
    raw: Rc<RefCell<Raw>>,
    registry: Rc<registry::Registry>,
    config: options::Options,
    moves: PointerObserver,
    buttons: PointerButtonObserver,
    session: Option<Session>,
    transition: Option<(u64, Drag, PanEvent)>,
}
impl DragState {
    pub(super) fn new<W: Widget>(view: &W, ctx: &mut BuildContext<'_>) -> anyhow::Result<Self> {
        let owner = view.id();
        let raw = Rc::new(RefCell::new(Raw::new(owner, ctx.tree.scope().clone())));
        let registry = ctx
            .window_shared(registry::Registry::default)
            .upgrade()
            .expect("live window drag registry");
        registry.insert(owner, &raw);
        let candidates = registry.clone();
        let output = raw.clone();
        let interaction = view.interaction_handle();
        let buttons = ctx.pointer_button_observer(owner, move |event| {
            let options = output.borrow().options.clone();
            let nearest =
                options.propagation || candidates.nearest(event.pointer, owner, options.axes);
            let mut raw = output.borrow_mut();
            let point = Point::new(
                f64::from(event.pointer.position.0),
                f64::from(event.pointer.position.1),
            );
            match event.change {
                PointerButtonChange::Pressed {
                    button: MouseButton::Left,
                    first: true,
                } if interaction.is_enabled() && event.pointer.is_within(owner) => {
                    let drag = nearest
                        && raw.reference_ready
                        && raw.options.listener
                        && raw.options.axes != Drag::None;
                    if drag || !raw.pan.is_empty() {
                        raw.start(point, drag);
                    }
                }
                PointerButtonChange::Released { last: true, .. } => raw.end(point, false),
                PointerButtonChange::Cancelled { .. } => raw.end(point, true),
                _ => {}
            }
            Ok(())
        })?;
        let output = raw.clone();
        let moves = ctx.pointer_observer(owner, move |pointer| {
            let mut raw = output.borrow_mut();
            if raw.tracking {
                let point =
                    Point::new(f64::from(pointer.position.0), f64::from(pointer.position.1));
                let local = raw.map(point);
                // Pan observation alone must not consume a control's ordinary click.
                if raw.drag_input
                    && (local.x - raw.origin.x).hypot(local.y - raw.origin.y)
                        >= raw.options.threshold
                {
                    pointer.suppress_primary_click();
                }
                raw.last = point;
                let time = raw.time();
                raw.push(Input::Move { point, time });
            }
            Ok(())
        })?;
        let subscription = view
            .get_base()
            .motion_subscription(owner, &raw.borrow().wake);
        raw.borrow_mut().subscription = Some(subscription);
        let retired = raw.clone();
        let removed = Rc::downgrade(&registry);
        ctx.on_unmount(owner, move |_| {
            if let Some(registry) = removed.upgrade() {
                registry.remove(owner);
            }
            let retired_resources = {
                let mut raw = retired.borrow_mut();
                raw.retire();
                (
                    std::mem::take(&mut raw.pan),
                    std::mem::take(&mut raw.drag),
                    raw.subscription.take(),
                    raw.reference.take(),
                )
            };
            // An actually unmounted widget can remain retained as a Rust value. Its
            // external geometry subscriptions must retire now, not only on Rust Drop.
            drop(retired_resources);
            Ok(())
        })?;
        Ok(Self {
            raw,
            registry,
            config: Default::default(),
            moves,
            buttons,
            session: None,
            transition: None,
        })
    }
    pub(super) fn controls(&self) -> DragControls {
        DragControls(Rc::downgrade(&self.raw))
    }
    pub(super) fn has_pan(&self) -> bool {
        !self.raw.borrow().pan.is_empty()
    }
    pub(super) fn has_pending(&self) -> bool {
        !self.raw.borrow().queue.is_empty()
    }
    pub(super) fn handler(&mut self, drag: bool, callback: Handler) {
        if drag {
            self.raw.borrow_mut().drag.push(callback);
        } else {
            self.raw.borrow_mut().pan.push(callback);
        }
        self.buttons.set_enabled(true);
        self.moves.set_enabled(true);
    }
    pub(super) fn configure(&mut self, options: options::Options) {
        let options = options.for_input();
        let mut raw = self.raw.borrow_mut();
        if self.config != options {
            let point = raw.last;
            raw.end(point, true);
            self.transition = None;
            raw.options = options.clone();
            self.config = options;
        }
        let enabled = raw.options.axes != Drag::None || !raw.pan.is_empty();
        self.buttons.set_enabled(enabled);
        self.moves.set_enabled(enabled);
    }
    pub(super) fn size(&mut self, width: f64, height: f64) {
        self.raw.borrow_mut().center = Point::new(width / 2.0, height / 2.0);
    }
    pub(super) fn geometry(&mut self, basis: Affine, collapsed: bool) -> anyhow::Result<bool> {
        let mut raw = self.raw.borrow_mut();
        if collapsed || crate::utils::transform::is_collapsed(basis) {
            anyhow::ensure!(
                basis.as_coeffs().iter().all(|value| value.is_finite()),
                "invalid drag transform"
            );
            raw.geometry_ready = false;
            raw.reference_ready = false;
            let point = raw.last;
            raw.end(point, true);
            return Ok(false);
        }
        let inverse = crate::utils::transform::try_inverse(basis)
            .ok_or_else(|| anyhow::anyhow!("invalid drag transform"))?;
        raw.geometry_ready = true;
        if raw.inverse != inverse {
            raw.inverse = inverse;
            if raw.tracking {
                let (point, time) = (raw.last, raw.time());
                raw.push(Input::Move { point, time });
            }
        }
        Ok(true)
    }
    fn emit(&self, ctx: &mut BuildContext<'_>, drag: bool, event: PanEvent) -> anyhow::Result<()> {
        let handlers = {
            let raw = self.raw.borrow();
            if drag {
                raw.drag.clone()
            } else {
                raw.pan.clone()
            }
        };
        for handler in handlers {
            handler(ctx, event)?;
        }
        Ok(())
    }
    pub(super) fn apply<W: Widget>(
        &mut self,
        view: &W,
        ctx: &mut BuildContext<'_>,
        control: &MotionController,
        visible: bool,
    ) -> anyhow::Result<()> {
        if let Err(error) = self.prepare(view, ctx, control, visible) {
            self.session = None;
            self.transition = None;
            {
                let mut raw = self.raw.borrow_mut();
                raw.tracking = false;
                raw.queue.clear();
            }
            let mut errors = crate::errors::TeardownErrors::default();
            errors.record(Err::<(), _>(error));
            errors.record(control.abandon_drag(ctx));
            return Ok(errors.finish()?);
        }
        Ok(())
    }
}
impl Drop for DragState {
    fn drop(&mut self) {
        self.moves.set_enabled(false);
        self.buttons.set_enabled(false);
    }
}
#[cfg(test)]
mod tests;
