//! Window-scoped shared element association. The core owns stack/projection/alpha algorithms.
mod registry;
mod state;
mod values;
use super::{MotionController, MotionProps};
use crate::{
    build::{BuildContext, Widget},
    layout::LayoutTreeScope,
    var::{StateCell, Subscription},
};
use registry::Registry;
pub(super) use state::State;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
pub(super) use values::Values;

#[derive(Clone)]
pub struct LayoutGroup {
    registry: Weak<Registry>,
    scope: LayoutTreeScope,
    id: u64,
}
impl LayoutGroup {
    /// An explicit namespace for layout_id values in one real native window.
    pub fn new(ctx: &mut BuildContext<'_>) -> Self {
        let registry = Registry::get(ctx);
        let id = registry.allocate_group();
        Self {
            registry: Rc::downgrade(&registry),
            scope: ctx.tree.scope().clone(),
            id,
        }
    }
    pub fn is_alive(&self) -> bool {
        self.registry.strong_count() != 0
    }
}
impl PartialEq for LayoutGroup {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.registry.ptr_eq(&other.registry)
    }
}
impl Eq for LayoutGroup {}
impl std::fmt::Debug for LayoutGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayoutGroup")
            .field("id", &self.id)
            .field("alive", &self.is_alive())
            .finish()
    }
}
type Key = (u64, String);

pub(super) struct Membership {
    pub(super) state: Rc<State>,
    registry: Weak<Registry>,
    _subscription: Subscription,
}
impl Membership {
    pub(super) fn validate(props: &MotionProps, ctx: &BuildContext<'_>) -> anyhow::Result<()> {
        if let Some(group) = &props.layout_group {
            anyhow::ensure!(
                group.is_alive() && &group.scope == ctx.tree.scope(),
                "layout group belongs to a retired or different native window"
            );
        }
        Ok(())
    }
    pub(super) fn configure<W: Widget>(
        view: &W,
        ctx: &mut BuildContext<'_>,
        control: &MotionController,
        progress: StateCell<f64>,
    ) -> anyhow::Result<()> {
        let (key, dependency, crossfade, existing) = {
            let node = control.0.borrow();
            (
                node.props.layout_id.as_ref().map(|id| {
                    (
                        node.props.layout_group.as_ref().map_or(0, |group| group.id),
                        id.clone(),
                    )
                }),
                node.props.layout_dependency,
                node.props.crossfade,
                node.shared.as_ref().map(|m| m.state.clone()),
            )
        };
        if let Some(existing) = existing
            && key.as_ref() == Some(&existing.key)
        {
            existing.dependency.set(dependency);
            existing.crossfade.set(crossfade);
            return Ok(());
        }
        let old = control.0.borrow_mut().shared.take();
        drop(old);
        let Some(key) = key else {
            return Ok(());
        };
        let registry = Registry::get(ctx);
        let state = Rc::new(State {
            id: control.0.borrow().presentation_slot,
            key,
            live: Cell::new(true),
            present: Cell::new(true),
            dependency: Cell::new(dependency),
            crossfade: Cell::new(crossfade),
            hidden: Cell::new(false),
            lead: RefCell::default(),
            follow_watch: RefCell::default(),
            pending: Cell::new(None),
            source: Cell::new(None),
            pose: Cell::new(None),
            progress,
            handle: RefCell::default(),
            opacity: Cell::new(control.current(super::Property::Opacity)?),
            values: Cell::new(Values::default()),
            measured: Cell::new(false),
            followers: Cell::new(false),
            wake: StateCell::new(0),
        });
        let subscription = view.get_base().motion_subscription(view.id(), &state.wake);
        registry.insert(&state);
        control.0.borrow_mut().shared = Some(Self {
            state,
            registry: Rc::downgrade(&registry),
            _subscription: subscription,
        });
        Ok(())
    }
    pub(super) fn set_present(&self, present: bool) {
        if self.state.present.replace(present) != present
            && let Some(registry) = self.registry.upgrade()
        {
            if present {
                registry.promote(&self.state);
            } else {
                registry.relegate(&self.state);
            }
        }
    }
    pub(super) fn pending_exit(&self) -> bool {
        self.state.pending_exit()
    }
}
impl Drop for Membership {
    fn drop(&mut self) {
        self.state.live.set(false);
        if let Some(registry) = self.registry.upgrade() {
            registry.remove(&self.state);
        }
        drop(self.state.follow_watch.borrow_mut().take());
    }
}
