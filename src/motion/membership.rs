//! A retained child owns only the temporary layout declarations it changes.
use super::{MotionController, registry::Registry};
use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    layout::{Style, StyleExt},
    scene::scene::RetainedPresentation,
    utils::flags::common::CommonFlag,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
pub(super) struct Member(pub(super) Rc<RefCell<MemberState>>);
pub(super) struct MemberState {
    pub root: Option<ElementId>,
    pub generation: u64,
    pub present: bool,
    pub pop: bool,
    pub applied: bool,
    exit_presentation: RetainedPresentation,
    pub group: gfx_motion::presence::ExitGroup,
    pub redraw: std::rc::Weak<std::cell::Cell<bool>>,
}
impl Member {
    pub(super) fn new(generation: u64, exit_presentation: RetainedPresentation) -> Self {
        Self(Rc::new(RefCell::new(MemberState {
            root: None,
            generation,
            present: true,
            pop: false,
            applied: false,
            exit_presentation,
            group: Default::default(),
            redraw: Default::default(),
        })))
    }
    pub(super) fn update(&self, generation: u64, present: bool, pop: bool) {
        let mut state = self.0.borrow_mut();
        if (state.generation, state.present, state.pop) != (generation, present, pop) {
            state.generation = generation;
            state.present = present;
            state.pop = pop;
            state.applied = false;
        }
    }
}
pub(super) struct Membership {
    pub signal: Member,
    popped: Option<Style>,
}
impl Membership {
    pub(super) fn new(signal: Member) -> Self {
        Self {
            signal,
            popped: None,
        }
    }
    pub(super) fn exiting(&self) -> bool {
        !self.signal.0.borrow().present
    }
    pub(super) fn prepare<W: Widget + StyleExt>(
        &mut self,
        view: &mut W,
        ctx: &mut BuildContext<'_>,
        control: &MotionController,
    ) -> anyhow::Result<()> {
        let (present, pop, applied, exit_presentation) = {
            let state = self.signal.0.borrow();
            (
                state.present,
                state.pop,
                state.applied,
                state.exit_presentation,
            )
        };
        if applied {
            return Ok(());
        }
        control.0.borrow().validate(ctx)?;
        Registry::get(ctx).exit(ctx, view.id(), !present)?;
        ctx.scene.set_presentation_only(
            ctx.tree,
            view.id(),
            (!present).then_some(exit_presentation),
        );
        if pop && self.popped.is_none() {
            let layout = *ctx.tree.layout(view.id())?;
            // A clone reads the same state but deliberately does not own its subscription.
            // Move just the overridden declarations, preserving both subscriptions and sources.
            let mut saved = Style::default();
            let style = view.style_mut();
            std::mem::swap(&mut saved.position, &mut style.position);
            std::mem::swap(&mut saved.inset_left, &mut style.inset_left);
            std::mem::swap(&mut saved.inset_right, &mut style.inset_right);
            std::mem::swap(&mut saved.inset_top, &mut style.inset_top);
            std::mem::swap(&mut saved.inset_bottom, &mut style.inset_bottom);
            std::mem::swap(&mut saved.width, &mut style.width);
            saved.width_explicit = style.width_explicit;
            std::mem::swap(&mut saved.height, &mut style.height);
            std::mem::swap(&mut saved.margin_left, &mut style.margin_left);
            std::mem::swap(&mut saved.margin_right, &mut style.margin_right);
            std::mem::swap(&mut saved.margin_top, &mut style.margin_top);
            std::mem::swap(&mut saved.margin_bottom, &mut style.margin_bottom);
            self.popped = Some(saved);
            view.position(taffy::Position::Absolute)
                .inset_left(taffy::LengthPercentageAuto::length(layout.location.x))
                .inset_top(taffy::LengthPercentageAuto::length(layout.location.y))
                .inset_right(taffy::LengthPercentageAuto::auto())
                .inset_bottom(taffy::LengthPercentageAuto::auto())
                .width(taffy::Dimension::length(layout.size.width))
                .height(taffy::Dimension::length(layout.size.height))
                .margin_left(taffy::LengthPercentageAuto::length(0.0))
                .margin_right(taffy::LengthPercentageAuto::length(0.0))
                .margin_top(taffy::LengthPercentageAuto::length(0.0))
                .margin_bottom(taffy::LengthPercentageAuto::length(0.0));
        } else if !pop && let Some(saved) = self.popped.take() {
            let style = view.style_mut();
            style.position = saved.position;
            style.inset_left = saved.inset_left;
            style.inset_right = saved.inset_right;
            style.inset_top = saved.inset_top;
            style.inset_bottom = saved.inset_bottom;
            style.width = saved.width;
            style.width_explicit = saved.width_explicit;
            style.height = saved.height;
            style.margin_left = saved.margin_left;
            style.margin_right = saved.margin_right;
            style.margin_top = saved.margin_top;
            style.margin_bottom = saved.margin_bottom;
            view.get_base_mut()
                .add_common_dirty(CommonFlag::LAYOUT_DIRTY);
        }
        self.signal.0.borrow_mut().applied = true;
        Ok(())
    }
}
