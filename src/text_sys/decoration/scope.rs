use super::TextUnderlinePaint;
use crate::{
    build::BuildContext,
    ids::ElementId,
    layout::LayoutTree,
    var::{StateCell, VarCellArg},
};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;
use std::{cell::Cell, rc::Rc};

#[derive(Clone)]
pub(crate) enum UnderlineSource {
    Fixed(TextUnderlinePaint),
    Reactive(StateCell<Option<TextUnderlinePaint>>),
}

impl UnderlineSource {
    pub(crate) fn paint(&self) -> Option<TextUnderlinePaint> {
        match self {
            Self::Fixed(paint) => Some(*paint),
            Self::Reactive(source) => source.get_val(),
        }
    }
}

impl PartialEq for UnderlineSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Fixed(a), Self::Fixed(b)) => a == b,
            (Self::Reactive(a), Self::Reactive(b)) => Rc::ptr_eq(&a.get(), &b.get()),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct UnderlineRevision {
    pub has_sources: bool,
    generation: u64,
}

#[derive(Default)]
struct Declaration {
    source: Option<UnderlineSource>,
    isolates: bool,
}

#[derive(Default)]
pub(crate) struct UnderlineRegistry {
    entries: FxHashMap<ElementId, Declaration>,
    pub(crate) revision: Rc<Cell<UnderlineRevision>>,
}

impl UnderlineRegistry {
    fn advance(&self) {
        self.revision.set(UnderlineRevision {
            has_sources: self.entries.values().any(|entry| entry.source.is_some()),
            generation: self.revision.get().generation.wrapping_add(1),
        });
    }

    pub(crate) fn sources(
        &self,
        tree: &LayoutTree,
        id: ElementId,
    ) -> anyhow::Result<SmallVec<UnderlineSource, 2>> {
        let mut sources = SmallVec::new();
        for node in tree.node(id)?.ancestors() {
            let entry = self.entries.get(&node.id());
            if let Some(source) = entry.and_then(|entry| entry.source.as_ref()) {
                sources.push(source.clone());
            }
            // The boundary's own decoration is local to it. Only propagation from above
            // stops here, including for positioned Text and for native atomic inline boxes.
            if node.style().position == taffy::Position::Absolute
                || entry.is_some_and(|entry| entry.isolates)
            {
                break;
            }
        }
        Ok(sources)
    }
}

impl BuildContext<'_> {
    /// Supply a paint-only underline to this owner's in-flow content. Each origin retains its
    /// own line geometry and color. A reactive None clears this origin, and the owner ends the
    /// declaration's lifetime. Out-of-flow and explicit decoration boundaries isolate subtrees.
    pub fn provide_text_underline<'a>(
        &mut self,
        owner: ElementId,
        source: impl Into<VarCellArg<'a, Option<TextUnderlinePaint>>>,
    ) -> anyhow::Result<()> {
        let source = match source.into() {
            VarCellArg::Value(value) => value.map(UnderlineSource::Fixed),
            VarCellArg::State(state) => Some(UnderlineSource::Reactive(state.clone())),
        };
        self.update_underline_declaration(owner, move |entry| {
            if entry.source == source {
                return false;
            }
            entry.source = source;
            true
        })
    }

    /// Treat the owner as an atomic text-decoration box. Its local decorations still apply.
    pub fn set_text_decoration_boundary(
        &mut self,
        owner: ElementId,
        isolates: bool,
    ) -> anyhow::Result<()> {
        self.update_underline_declaration(owner, |entry| {
            std::mem::replace(&mut entry.isolates, isolates) != isolates
        })
    }

    fn update_underline_declaration(
        &mut self,
        owner: ElementId,
        update: impl FnOnce(&mut Declaration) -> bool,
    ) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        if let Some(entry) = self.scene.text_underlines.entries.get_mut(&owner) {
            if !update(entry) {
                return Ok(());
            }
        } else {
            let mut entry = Declaration::default();
            if !update(&mut entry) {
                return Ok(());
            }
            self.on_unmount(owner, move |ctx| {
                ctx.scene.text_underlines.entries.remove(&owner);
                ctx.scene.text_underlines.advance();
                ctx.redraw_signal.set(true);
                Ok(())
            })?;
            self.scene.text_underlines.entries.insert(owner, entry);
        }
        self.scene.text_underlines.advance();
        self.redraw_signal.set(true);
        Ok(())
    }
}
