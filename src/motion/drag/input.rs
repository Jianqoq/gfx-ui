//! Coalesce moves, preserve button boundaries, and invalidate native preparation.
use super::{PanEvent, PanPhase, options::Options};
use crate::{build::BuildContext, ids::ElementId, layout::LayoutTreeScope, var::StateCell};
use gfx_motion::gestures::Point;
use peniko::kurbo::Affine;
use std::{cell::RefCell, collections::VecDeque, rc::Rc, time::Instant};

pub(super) type Handler = Rc<dyn Fn(&mut BuildContext<'_>, PanEvent) -> anyhow::Result<()>>;
#[derive(Clone)]
pub(super) enum Input {
    Start {
        point: Point,
        time: f64,
        drag: bool,
        options: Box<Options>,
        snap_to_cursor: bool,
    },
    Move {
        point: Point,
        time: f64,
    },
    End {
        point: Point,
        time: f64,
        cancelled: bool,
    },
}
pub(super) struct Raw {
    pub owner: ElementId,
    pub scope: LayoutTreeScope,
    pub alive: bool,
    pub options: Options,
    pub tracking: bool,
    pub drag_input: bool,
    pub reference_ready: bool,
    pub geometry_ready: bool,
    pub lock: std::rc::Weak<std::cell::Cell<bool>>,
    pub inverse: Affine,
    pub origin: Point,
    pub center: Point,
    pub last: Point,
    pub queue: VecDeque<Input>,
    pub pan: Vec<Handler>,
    pub drag: Vec<Handler>,
    pub wake: StateCell<u64>,
    pub subscription: Option<crate::var::Subscription>,
    pub reference: Option<super::constraint::Reference>,
    epoch: Instant,
}
impl Raw {
    pub fn new(owner: ElementId, scope: LayoutTreeScope) -> Self {
        Self {
            owner,
            scope,
            alive: true,
            options: Default::default(),
            tracking: false,
            drag_input: false,
            reference_ready: true,
            // Identity is only a placeholder until the first accepted native geometry.
            geometry_ready: false,
            lock: Default::default(),
            inverse: Affine::IDENTITY,
            origin: Point::ZERO,
            center: Point::ZERO,
            last: Point::ZERO,
            queue: Default::default(),
            pan: Vec::new(),
            drag: Vec::new(),
            wake: StateCell::new(0),
            subscription: None,
            reference: None,
            epoch: Instant::now(),
        }
    }
    pub fn time(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }
    pub fn map(&self, point: Point) -> Point {
        let point = self.inverse * peniko::kurbo::Point::new(point.x, point.y);
        Point::new(point.x, point.y)
    }
    pub fn push(&mut self, input: Input) {
        if matches!(input, Input::Move { .. })
            && matches!(self.queue.back(), Some(Input::Move { .. }))
        {
            self.queue.pop_back();
        }
        self.queue.push_back(input);
        self.wake.set(self.wake.get_val().wrapping_add(1));
    }
    pub fn start(&mut self, point: Point, drag: bool) {
        self.start_with_options(point, drag, DragStartOptions::default());
    }
    fn start_with_options(&mut self, point: Point, drag: bool, options: DragStartOptions) {
        if self.tracking || !self.geometry_ready {
            return;
        }
        self.tracking = true;
        self.drag_input = drag;
        self.origin = self.map(point);
        self.last = point;
        // Capture the down point now. Only subsequent move coordinates are
        // re-transformed through the latest parent matrix during preparation.
        self.push(Input::Start {
            point: self.origin,
            time: self.time(),
            drag,
            options: Box::new(self.options.clone()),
            snap_to_cursor: options.snap_to_cursor,
        });
    }
    pub fn end(&mut self, point: Point, cancelled: bool) {
        if !self.tracking {
            return;
        }
        self.tracking = false;
        self.last = point;
        self.push(Input::End {
            point,
            time: self.time(),
            cancelled,
        });
    }
    pub fn retire(&mut self) {
        if let Some(lock) = self.lock.upgrade() {
            lock.set(false);
        }
        self.alive = false;
        self.tracking = false;
        self.queue.clear();
    }
    pub fn validate(&self, ctx: &BuildContext<'_>) -> anyhow::Result<()> {
        anyhow::ensure!(self.alive, "gesture owner was removed");
        anyhow::ensure!(
            &self.scope == ctx.tree.scope(),
            "gesture belongs to another window"
        );
        ctx.validate_owner(self.owner)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DragStartOptions {
    pub snap_to_cursor: bool,
}

/// A weak input command handle; retaining it never retains an unmounted component.
#[derive(Clone)]
pub struct DragControls(pub(super) std::rc::Weak<RefCell<Raw>>);
impl DragControls {
    pub fn is_alive(&self) -> bool {
        self.0.upgrade().is_some_and(|raw| raw.borrow().alive)
    }
    /// Begin from a real primary-pointer transaction, including a handle outside the owner.
    pub fn start(&self, ctx: &BuildContext<'_>, point: Point) -> anyhow::Result<()> {
        self.start_with_options(ctx, point, DragStartOptions::default())
    }
    pub fn start_with_options(
        &self,
        ctx: &BuildContext<'_>,
        point: Point,
        options: DragStartOptions,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            point.x.is_finite() && point.y.is_finite(),
            "drag pointer must be finite"
        );
        let raw = self
            .0
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("gesture owner was removed"))?;
        let mut raw = raw.borrow_mut();
        raw.validate(ctx)?;
        anyhow::ensure!(
            raw.options.axes != super::Drag::None,
            "drag axes must be configured"
        );
        anyhow::ensure!(raw.reference_ready, "drag constraint is unavailable");
        anyhow::ensure!(
            raw.geometry_ready,
            "drag geometry is unavailable before layout"
        );
        anyhow::ensure!(
            ctx.scene
                .held_pointer_buttons()
                .contains(&crate::input::MouseButton::Left),
            "drag requires a held primary pointer"
        );
        raw.start_with_options(point, true, options);
        Ok(())
    }
    pub fn stop(&self, ctx: &BuildContext<'_>) -> anyhow::Result<()> {
        self.end(ctx, false)
    }
    pub fn cancel(&self, ctx: &BuildContext<'_>) -> anyhow::Result<()> {
        self.end(ctx, true)
    }
    fn end(&self, ctx: &BuildContext<'_>, cancelled: bool) -> anyhow::Result<()> {
        let raw = self
            .0
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("gesture owner was removed"))?;
        let mut raw = raw.borrow_mut();
        raw.validate(ctx)?;
        let point = raw.last;
        raw.end(point, cancelled);
        Ok(())
    }
}

pub(super) fn event(
    phase: PanPhase,
    info: gfx_motion::gestures::PanInfo,
    cancelled: bool,
    direction: Option<gfx_motion::gestures::DragAxis>,
) -> PanEvent {
    PanEvent {
        phase,
        info,
        cancelled,
        direction,
    }
}
