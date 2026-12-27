//! Retained text declarations contributed by wrappers that share one native element.
use super::{
    TextColorReading, TextStyle,
    registry::{StyleRevision, TextStyleSource},
};
use crate::{
    build::BuildContext,
    ids::ElementId,
    layout::LayoutTreeScope,
    var::{State, VarArg},
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ops::Bound::{Excluded, Unbounded},
    rc::{Rc, Weak},
};

#[derive(Default)]
pub(super) struct OverlaySlots {
    next: Cell<u64>,
    sources: RefCell<BTreeMap<u64, Option<TextStyleSource>>>,
}

impl OverlaySlots {
    pub(super) fn reserve(
        self: &Rc<Self>,
        owner: ElementId,
        window: LayoutTreeScope,
        revision: Weak<Cell<StyleRevision>>,
        redraw: Weak<Cell<bool>>,
    ) -> anyhow::Result<TextStyleOverlay> {
        let key = self
            .next
            .get()
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("text style overlay slots exhausted"))?;
        self.next.set(key);
        self.sources.borrow_mut().insert(key, None);
        Ok(TextStyleOverlay {
            owner,
            window,
            key,
            slots: Rc::downgrade(self),
            revision,
            redraw,
        })
    }

    pub(super) fn append_to(&self, sources: &mut Vec<State<TextStyle>>, before: Option<u64>) {
        let end = before.map_or(Unbounded, Excluded);
        sources.extend(
            self.sources
                .borrow()
                .range((Unbounded, end))
                .rev()
                .filter_map(|(_, source)| source.as_ref().map(|source| source.state.clone())),
        );
    }
}

/// A retained text recipe on a composed native root. Rebinding preserves its precedence.
/// Later overlays win per property, between component defaults and application-authored fields.
/// The handle or its owner can retire the recipe independently of other declarations on the root.
pub struct TextStyleOverlay {
    owner: ElementId,
    window: LayoutTreeScope,
    key: u64,
    slots: Weak<OverlaySlots>,
    revision: Weak<Cell<StyleRevision>>,
    redraw: Weak<Cell<bool>>,
}

impl TextStyleOverlay {
    /// Set or replace the overlay's source, keeping its slot and other recipes.
    pub fn set<'a>(
        &self,
        ctx: &BuildContext,
        style: impl Into<VarArg<'a, TextStyle>>,
    ) -> anyhow::Result<()> {
        let slots = self.live(ctx)?;
        let source = TextStyleSource::from(style.into());
        source.state.get_ref().validate()?;
        self.replace(&slots, Some(source))
    }

    /// Withdraw this recipe and preserve its original precedence for future updates.
    pub fn clear(&self, ctx: &BuildContext) -> anyhow::Result<()> {
        let slots = self.live(ctx)?;
        self.replace(&slots, None)
    }

    /// Observe the color beneath this overlay, including earlier overlays and component defaults.
    /// This is the underlying value a composed color transition can safely depend on.
    pub fn underlying_color(&self, ctx: &mut BuildContext) -> anyhow::Result<TextColorReading> {
        self.live(ctx)?;
        TextColorReading::below_overlay(ctx, self.owner, self.key)
    }

    fn live(&self, ctx: &BuildContext) -> anyhow::Result<Rc<OverlaySlots>> {
        anyhow::ensure!(
            &self.window == ctx.tree.scope(),
            "text style overlay belongs to another window"
        );
        ctx.validate_owner(self.owner)?;
        self.slots
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("text style overlay has retired"))
    }

    fn replace(&self, slots: &OverlaySlots, source: Option<TextStyleSource>) -> anyhow::Result<()> {
        let previous = {
            let mut sources = slots.sources.borrow_mut();
            let target = sources
                .get_mut(&self.key)
                .ok_or_else(|| anyhow::anyhow!("text style overlay has retired"))?;
            if target.is_none() && source.is_none() {
                return Ok(());
            }
            std::mem::replace(target, source)
        };
        self.invalidate();
        drop(previous);
        Ok(())
    }

    fn invalidate(&self) {
        if let Some(revision) = self.revision.upgrade() {
            revision.set(StyleRevision {
                version: revision.get().version.wrapping_add(1),
                ..revision.get()
            });
        }
        if let Some(redraw) = self.redraw.upgrade() {
            redraw.set(true);
        }
    }
}

impl Drop for TextStyleOverlay {
    fn drop(&mut self) {
        if let Some(slots) = self.slots.upgrade() {
            let previous = slots.sources.borrow_mut().remove(&self.key).flatten();
            if previous.is_some() {
                self.invalidate();
            }
            drop(previous);
        }
    }
}
