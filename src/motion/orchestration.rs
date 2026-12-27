//! Logical joins use accepted core completions; native preparation never estimates elapsed time.
use super::{AnimationType, MotionController, controller::Node, registry::Registry};
use crate::build::BuildContext;
use gfx_motion::{
    AnimationHandle, CompletionStatus as Status, CompletionToken,
    variants::{ChildrenTiming, OrchestrationAction as Action, OrchestrationRun, When},
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::{Rc, Weak},
};
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Options {
    pub when: When,
    pub timing: ChildrenTiming,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChildStagger {
    Automatic(f64, gfx_motion::timeline::StaggerOptions),
    Prepared(gfx_motion::timeline::Stagger),
}
impl ChildStagger {
    pub fn validate(&self) -> anyhow::Result<()> {
        if let Self::Automatic(interval, options) = self {
            gfx_motion::timeline::Stagger::new(*interval, 1, *options)?;
        }
        Ok(())
    }
    fn delays(&self, count: usize) -> anyhow::Result<Vec<f64>> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let automatic;
        let plan = match self {
            Self::Automatic(interval, options) => {
                automatic = gfx_motion::timeline::Stagger::new(*interval, count, *options)?;
                &automatic
            }
            Self::Prepared(plan) => plan,
        };
        anyhow::ensure!(plan.len() == count, "stagger plan child count changed");
        (0..count)
            .map(|index| plan.delay(index).map_err(Into::into))
            .collect()
    }
}
pub(super) struct Plan {
    node: Weak<RefCell<Node>>,
    kind: AnimationType,
    layer: super::Visual,
    delay: f64,
    options: Options,
    stagger: Option<ChildStagger>,
    child_delays: Option<Vec<f64>>,
    run: OrchestrationRun,
    own: Option<Vec<(AnimationHandle, CompletionToken)>>,
    candidates: Vec<MotionController>,
    children: Option<Vec<Rc<RefCell<Plan>>>>,
    status: Status,
    held: Vec<Weak<RefCell<Node>>>,
    pending: VecDeque<Action>,
}
fn join(statuses: impl Iterator<Item = Status>) -> Status {
    let mut pending = false;
    for status in statuses {
        match status {
            Status::Cancelled => return Status::Cancelled,
            Status::Pending => pending = true,
            Status::Complete => {}
        }
    }
    if pending {
        Status::Pending
    } else {
        Status::Complete
    }
}
impl Plan {
    pub(super) fn status(&self) -> Status {
        self.status
    }
    pub(super) fn new(
        ctx: &mut BuildContext<'_>,
        registry: &Registry,
        control: &MotionController,
        kind: AnimationType,
        delay: f64,
    ) -> anyhow::Result<Rc<RefCell<Self>>> {
        control.defer_context(registry.context_for(ctx, control)?);
        control.seed(ctx)?;
        let layer = control.resolve_run(kind)?;
        let options = control.0.borrow().props.orchestration.unwrap_or_default();
        options.timing.validate()?;
        let candidates = registry.variant_children(ctx, control)?;
        let plan = Rc::new(RefCell::new(Self {
            node: Rc::downgrade(&control.0),
            kind,
            layer,
            delay,
            options,
            stagger: control.0.borrow().props.child_stagger.clone(),
            child_delays: None,
            run: OrchestrationRun::new(options.when),
            own: None,
            candidates,
            children: None,
            status: Status::Pending,
            held: Vec::new(),
            pending: VecDeque::new(),
        }));
        Self::hold(ctx, registry, control, kind, &plan)?;
        Ok(plan)
    }
    fn hold(
        ctx: &mut BuildContext<'_>,
        registry: &Registry,
        control: &MotionController,
        kind: AnimationType,
        plan: &Rc<RefCell<Self>>,
    ) -> anyhow::Result<()> {
        // Preparing a descendant can run fallible resolvers. Accept all of them before
        // consuming any dirty layers or superseding an already installed plan.
        let mut prepared = Vec::new();
        Self::prepare_hold(ctx, registry, control, &mut prepared)?;
        let mut plan_state = plan.borrow_mut();
        for control in prepared {
            plan_state.held.push(Rc::downgrade(&control.0));
            let mut node = control.0.borrow_mut();
            let previous = node.layer_values.get(&kind).cloned().unwrap_or_default();
            node.suspended.insert(kind, previous);
            node.runs.insert(kind, Rc::downgrade(plan));
            node.orchestration_dirty.remove(&kind);
        }
        Ok(())
    }
    fn prepare_hold(
        ctx: &mut BuildContext<'_>,
        registry: &Registry,
        control: &MotionController,
        prepared: &mut Vec<MotionController>,
    ) -> anyhow::Result<()> {
        control.defer_context(registry.context_for(ctx, control)?);
        control.seed(ctx)?;
        prepared.push(control.clone());
        for child in registry.variant_children(ctx, control)? {
            Self::prepare_hold(ctx, registry, &child, prepared)?;
        }
        Ok(())
    }
    pub(super) fn advance(
        plan: &Rc<RefCell<Self>>,
        ctx: &mut BuildContext<'_>,
        registry: &Registry,
    ) -> anyhow::Result<()> {
        loop {
            let (node, kind, status) = {
                let p = plan.borrow();
                (p.node.upgrade(), p.kind, p.status)
            };
            if status != Status::Pending {
                return Ok(());
            }
            let Some(node) = node else {
                Self::cancel(plan);
                return Ok(());
            };
            let valid = {
                let node = node.borrow();
                node.is_live_in(ctx.tree.scope())
                    && node
                        .runs
                        .get(&kind)
                        .is_some_and(|run| run.ptr_eq(&Rc::downgrade(plan)))
            };
            if !valid {
                Self::cancel(plan);
                return Ok(());
            }
            let children = plan.borrow().children.clone();
            if let Some(children) = children {
                for child in children {
                    Self::advance(&child, ctx, registry)?;
                }
            }
            {
                let mut p = plan.borrow_mut();
                if p.pending.is_empty() {
                    let own = p.own.as_ref().map_or(Status::Pending, |tokens| {
                        join(tokens.iter().map(|(_, token)| token.status()))
                    });
                    let children = p.children.as_ref().map_or(Status::Pending, |children| {
                        join(children.iter().map(|child| child.borrow().status))
                    });
                    let actions = p.run.advance(own, children).collect::<Vec<_>>();
                    p.pending.extend(actions);
                }
            }
            let Some(action) = plan.borrow().pending.front().copied() else {
                return Ok(());
            };
            // Keep a failed start queued. The FSM must not consume a native validation failure
            // and leave a run permanently pending without an installed driver.
            match action {
                Action::StartSelf => {
                    let (layer, delay) = {
                        let p = plan.borrow();
                        (p.layer.clone(), p.delay)
                    };
                    let Some(tokens) =
                        MotionController(node.clone()).start_run(ctx, kind, layer, delay)?
                    else {
                        return Ok(());
                    };
                    plan.borrow_mut().own = Some(tokens);
                }
                Action::StartChildren => {
                    if plan.borrow().children.is_none() {
                        let candidates =
                            registry.variant_children(ctx, &MotionController(node.clone()))?;
                        // Child membership and document order are read when this gate opens,
                        // so a child removed during a long parent spring cannot block the join.
                        plan.borrow_mut().candidates = candidates;
                        plan.borrow_mut().children = Some(Vec::new());
                    }
                    let (candidates, options, delay, first) = {
                        let p = plan.borrow();
                        (
                            p.candidates.clone(),
                            p.options,
                            if p.options.when == When::Together {
                                p.delay
                            } else {
                                0.0
                            },
                            p.children.as_ref().expect("started child phase").len(),
                        )
                    };
                    let count = candidates.len();
                    if plan.borrow().child_delays.is_none() {
                        let extra = plan
                            .borrow()
                            .stagger
                            .as_ref()
                            .map(|stagger| stagger.delays(count))
                            .transpose()?
                            .unwrap_or_else(|| vec![0.0; count]);
                        let delays = (0..count)
                            .map(|index| {
                                let ordered = if options.timing.reverse {
                                    count - 1 - index
                                } else {
                                    index
                                };
                                let value = delay
                                    + options.timing.delay_for(index, count)?
                                    + extra[ordered];
                                anyhow::ensure!(value.is_finite(), "child delay overflow");
                                Ok(value)
                            })
                            .collect::<anyhow::Result<Vec<_>>>()?;
                        plan.borrow_mut().child_delays = Some(delays);
                    }
                    for (index, child) in candidates.into_iter().enumerate().skip(first) {
                        let held = child
                            .0
                            .borrow()
                            .runs
                            .get(&kind)
                            .is_some_and(|run| run.ptr_eq(&Rc::downgrade(plan)));
                        if !held {
                            Self::hold(ctx, registry, &child, kind, plan)?;
                        }
                        let child_delay = plan
                            .borrow()
                            .child_delays
                            .as_ref()
                            .expect("validated delays")[index];
                        anyhow::ensure!(child_delay.is_finite(), "child delay overflow");
                        let child = Self::new(ctx, registry, &child, kind, child_delay)?;
                        plan.borrow_mut()
                            .children
                            .as_mut()
                            .expect("started child phase")
                            .push(child);
                    }
                }
                Action::Complete => {
                    plan.borrow_mut().status = Status::Complete;
                }
                Action::Cancel => Self::cancel(plan),
            }
            plan.borrow_mut().pending.pop_front();
        }
    }
    fn cancel(plan: &Rc<RefCell<Self>>) {
        let (own, children, held, kind) = {
            let mut p = plan.borrow_mut();
            p.status = Status::Cancelled;
            (
                p.own.take(),
                p.children.take(),
                std::mem::take(&mut p.held),
                p.kind,
            )
        };
        if let Some(tokens) = own {
            for (handle, token) in tokens {
                if token.status() == Status::Pending {
                    handle.retire();
                }
            }
        }
        if let Some(children) = children {
            for child in children {
                Self::cancel(&child);
            }
        }
        for node in held.into_iter().filter_map(|node| node.upgrade()) {
            MotionController(node.clone()).cancel_measurement(plan);
            let mut node = node.borrow_mut();
            if node
                .runs
                .get(&kind)
                .is_some_and(|run| run.ptr_eq(&Rc::downgrade(plan)))
            {
                node.runs.remove(&kind);
                node.suspended.remove(&kind);
            }
        }
    }
}
