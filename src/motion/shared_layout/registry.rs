use super::*;
use gfx_motion::layout::{NodeStack, Promotion};
use std::collections::HashMap;

#[derive(Default)]
struct Stack {
    order: NodeStack<u32>,
    nodes: HashMap<u32, Weak<State>>,
}
#[derive(Default)]
pub(super) struct Registry {
    stacks: RefCell<HashMap<Key, Stack>>,
    next_group: Cell<u64>,
}
impl Registry {
    pub(super) fn get(ctx: &mut BuildContext<'_>) -> Rc<Self> {
        ctx.window_shared(Self::default)
            .upgrade()
            .expect("live native layout scope")
    }
    pub(super) fn allocate_group(&self) -> u64 {
        let next = self
            .next_group
            .get()
            .checked_add(1)
            .expect("layout group identity exhausted");
        self.next_group.set(next);
        next
    }
    pub(super) fn insert(&self, state: &Rc<State>) {
        let mut stacks = self.stacks.borrow_mut();
        let stack = stacks.entry(state.key.clone()).or_default();
        stack.nodes.insert(state.id, Rc::downgrade(state));
        stack.order.add(state.id);
        let removed = stack.order.prune_disconnected(state.id, |id| {
            stack
                .nodes
                .get(&id)
                .and_then(Weak::upgrade)
                .is_none_or(|node| !node.live.get() && node.snapshot().is_none())
        });
        for id in removed {
            stack.nodes.remove(&id);
        }
        if let Some(promotion) = stack.order.promote(state.id) {
            Self::handoff(stack, promotion);
        }
    }
    pub(super) fn promote(&self, state: &State) {
        if let Some(stack) = self.stacks.borrow_mut().get_mut(&state.key)
            && let Some(promotion) = stack.order.promote(state.id)
        {
            Self::handoff(stack, promotion);
        }
    }
    pub(super) fn relegate(&self, state: &State) {
        if let Some(stack) = self.stacks.borrow_mut().get_mut(&state.key)
            && let Some(promotion) = stack.order.relegate(state.id, |id| {
                stack
                    .nodes
                    .get(&id)
                    .and_then(Weak::upgrade)
                    .is_some_and(|node| node.live.get() && node.present.get())
            })
        {
            Self::handoff(stack, promotion);
        }
    }
    pub(super) fn remove(&self, state: &State) {
        let mut stacks = self.stacks.borrow_mut();
        let Some(stack) = stacks.get_mut(&state.key) else {
            return;
        };
        if let Some(promotion) = stack.order.remove(state.id) {
            Self::handoff(stack, promotion);
        }
        stack.nodes.remove(&state.id);
        for node in stack.nodes.values().filter_map(Weak::upgrade) {
            node.followers.set(stack.order.members().len() > 1);
        }
        if stack.order.members().is_empty() {
            stacks.remove(&state.key);
        }
    }
    fn handoff(stack: &Stack, promotion: Promotion<u32>) {
        let Some(lead) = stack.nodes.get(&promotion.lead).and_then(Weak::upgrade) else {
            return;
        };
        let previous = promotion
            .previous
            .and_then(|id| stack.nodes.get(&id))
            .and_then(Weak::upgrade);
        lead.hidden.set(false);
        let source = previous
            .as_ref()
            .filter(|previous| {
                previous.dependency.get().is_none()
                    || previous.dependency.get() != lead.dependency.get()
            })
            .and_then(|previous| previous.snapshot());
        lead.source.set(source);
        lead.pending.set(source);
        if source.is_some() {
            lead.progress.set_if_changed(0.0);
        }
        if !lead.crossfade.get()
            && let Some(previous) = previous
        {
            previous.hidden.set(true);
        }
        for state in stack.nodes.values().filter_map(Weak::upgrade) {
            *state.lead.borrow_mut() = Rc::downgrade(&lead);
            state.followers.set(stack.order.members().len() > 1);
            let watch = if state.id == lead.id {
                None
            } else {
                let follower = Rc::downgrade(&state);
                Some(lead.progress.watch(move |_| {
                    if let Some(state) = follower.upgrade() {
                        state.invalidate();
                    }
                }))
            };
            *state.follow_watch.borrow_mut() = watch;
            state.invalidate();
        }
    }
}
