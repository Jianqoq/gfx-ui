//! Record promoted descendants once, and append them to the current compositing scope.
use super::RenderCtx;
use crate::{
    ids::ElementId,
    layout::LayoutTree,
    rendering::{
        backend::{Canvas, RetainedNodeId},
        recording::{Recording, RecordingResultExt},
        retained_frame::ForegroundFragment,
    },
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ForegroundBoundary {
    Document,
    Portal(ElementId),
    DeclaredClip(ElementId),
    OwnedClip(ElementId),
    Effect(ElementId),
}

impl ForegroundBoundary {
    fn owner(self) -> Option<ElementId> {
        match self {
            Self::Document => None,
            Self::Portal(id) | Self::DeclaredClip(id) | Self::OwnedClip(id) | Self::Effect(id) => {
                Some(id)
            }
        }
    }
}

pub(crate) type ForegroundHits = FxHashMap<ForegroundBoundary, Rc<[ElementId]>>;

/// The ancestor index follows structural and ownership changes rather than paint frames.
#[derive(Default)]
pub(crate) struct ForegroundOwners {
    owners: FxHashSet<ElementId>,
    ancestors: Option<(u64, Rc<FxHashSet<ElementId>>)>,
}

impl ForegroundOwners {
    pub(crate) fn insert(&mut self, id: ElementId) {
        if self.owners.insert(id) {
            self.ancestors = None;
        }
    }

    pub(crate) fn remove(&mut self, id: ElementId) {
        if self.owners.remove(&id) {
            self.ancestors = None;
        }
    }

    pub(crate) fn plan(&mut self, tree: &LayoutTree) -> Option<Rc<FxHashSet<ElementId>>> {
        if self.owners.is_empty() {
            return None;
        }
        let revision = tree.structure_generation();
        if let Some((_, known)) = self.ancestors.as_ref().filter(|(key, _)| *key == revision) {
            return Some(known.clone());
        }
        let ancestors = Rc::new(
            self.owners
                .iter()
                .filter_map(|&id| tree.node(id).ok())
                .flat_map(|node| node.ancestors().map(|ancestor| ancestor.id()))
                .collect::<FxHashSet<_>>(),
        );
        self.ancestors = Some((revision, ancestors.clone()));
        Some(ancestors)
    }
}

pub(crate) struct ForegroundFrame {
    ancestors: Rc<FxHashSet<ElementId>>,
    hits: ForegroundHits,
}

impl ForegroundFrame {
    pub(crate) fn new(ancestors: Rc<FxHashSet<ElementId>>) -> Self {
        Self {
            ancestors,
            hits: ForegroundHits::default(),
        }
    }

    pub(crate) fn into_hits(self) -> ForegroundHits {
        self.hits
    }

    fn covers(&self, boundary: ForegroundBoundary) -> bool {
        boundary
            .owner()
            .is_none_or(|id| self.ancestors.contains(&id))
    }
}

pub(crate) struct ForegroundScope {
    boundary: Option<ForegroundBoundary>,
    layer: Option<RetainedNodeId>,
    fragments: Vec<(ElementId, Fragment)>,
}

enum Fragment {
    Retained(ForegroundFragment),
    Immediate(Box<Canvas>),
}

impl RenderCtx<'_> {
    #[doc(hidden)]
    pub fn with_foreground_widget(
        &mut self,
        id: ElementId,
        marked: bool,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording {
        // A promoted widget can delegate its surface to an alias with the same ID.
        // That surface is the scope's base paint. Capturing it again covers its children.
        if marked
            && self.can_capture_foreground()
            && self
                .foreground
                .as_ref()
                .and_then(|scope| scope.boundary.and_then(ForegroundBoundary::owner))
                != Some(id)
        {
            self.flush_deferred_layout().recording()?;
            self.capture_foreground(id, draw)
        } else {
            draw(self)
        }
    }

    pub(crate) fn with_foreground_boundary(
        &mut self,
        boundary: ForegroundBoundary,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording {
        if !self
            .foreground_frame
            .as_ref()
            .is_some_and(|frame| frame.covers(boundary))
        {
            return draw(self);
        }
        // Root aliases can establish the same boundary as the wrapped widget.
        // Collect once when both wrappers paint into the same compositor parent.
        if self.foreground.as_ref().and_then(|scope| scope.boundary) == Some(boundary)
            && self.can_capture_foreground()
        {
            return draw(self);
        }
        let ids = self.record_foreground_scope(Some(boundary), draw)?;
        if !ids.is_empty() {
            self.foreground_frame
                .as_mut()
                .expect("window foreground frame")
                .hits
                .insert(boundary, Rc::from(ids));
        }
        Recording::Continue(())
    }

    #[doc(hidden)]
    pub fn with_portal_foreground(
        &mut self,
        id: ElementId,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording {
        self.with_foreground_boundary(ForegroundBoundary::Portal(id), draw)
    }

    #[doc(hidden)]
    pub fn with_declared_clip_foreground(
        &mut self,
        id: ElementId,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording {
        self.with_foreground_boundary(ForegroundBoundary::DeclaredClip(id), draw)
    }

    #[doc(hidden)]
    pub fn with_isolated_foreground(
        &mut self,
        id: ElementId,
        authored: bool,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording {
        if !authored && self.can_capture_foreground() {
            draw(self)
        } else {
            self.with_foreground_boundary(ForegroundBoundary::Effect(id), draw)
        }
    }

    pub(crate) fn with_foreground_scope(
        &mut self,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording<Vec<ElementId>> {
        self.record_foreground_scope(None, draw)
    }

    fn record_foreground_scope(
        &mut self,
        boundary: Option<ForegroundBoundary>,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording<Vec<ElementId>> {
        let outer = self.foreground.replace(ForegroundScope {
            boundary,
            layer: self.retained_frame.as_deref().map(|frame| frame.layer_id()),
            fragments: Vec::new(),
        });
        // A scope established inside a native immediate layer keeps that
        // ancestor clip/effect around all of its normal and foreground draws.
        let canvas = (self.retained_frame.is_none() && !self.target_canvas.is_closed_for_append())
            .then(|| self.replace_canvas());
        let paint = draw(self);
        let result = self.finish_layout_paint(paint);
        let scope = self.foreground.take().expect("foreground recording scope");
        self.foreground = outer;
        let result = (|| {
            result?;
            let mut targets = Vec::with_capacity(scope.fragments.len());
            for (id, fragment) in scope.fragments {
                match fragment {
                    Fragment::Retained(fragment) => self
                        .retained_frame
                        .as_deref_mut()
                        .expect("retained foreground recording")
                        .append_foreground(self.target_canvas, fragment)
                        .recording()?,
                    Fragment::Immediate(canvas) => self.target_canvas.append(&canvas, (0.0, 0.0)),
                }
                targets.push(id);
            }
            Recording::Continue(targets)
        })();
        if let Some(canvas) = canvas {
            let recorded = std::mem::replace(self.target_canvas, canvas);
            if result.is_continue() {
                self.target_canvas.append(&recorded, (0.0, 0.0));
            }
        }
        result
    }

    pub(super) fn can_capture_foreground(&self) -> bool {
        self.foreground.as_ref().is_some_and(|scope| {
            if let Some(frame) = self.retained_frame.as_deref() {
                scope.layer == Some(frame.layer_id())
            } else {
                self.target_canvas.is_closed_for_append()
            }
        })
    }

    pub(super) fn capture_foreground(
        &mut self,
        id: ElementId,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording {
        let mut scope = self.foreground.take().expect("foreground recording scope");
        // A promoted subtree is one paint contribution. Its nested scopes and
        // authored layer operations are recorded together in the same fragment.
        let result = (|| {
            let fragment = if let Some(frame) = self.retained_frame.as_deref_mut() {
                let start = frame
                    .begin_foreground_fragment(self.target_canvas)
                    .recording()?;
                let paint = draw(self);
                self.finish_layout_paint(paint)?;
                Fragment::Retained(
                    self.retained_frame
                        .as_deref_mut()
                        .expect("retained foreground recording")
                        .finish_foreground_fragment(self.target_canvas, start)
                        .recording()?,
                )
            } else {
                let previous = self.replace_canvas();
                let paint = draw(self);
                let result = self.finish_layout_paint(paint);
                let recorded = std::mem::replace(self.target_canvas, previous);
                result?;
                Fragment::Immediate(Box::new(recorded))
            };
            scope.fragments.push((id, fragment));
            Recording::Continue(())
        })();
        self.foreground = Some(scope);
        result
    }

    fn replace_canvas(&mut self) -> Canvas {
        let surface = self.target_canvas.surface();
        std::mem::replace(self.target_canvas, Canvas::with_surface(surface))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build::Widget, elements::Rect, testing::with_build_context};

    #[test]
    fn window_foreground_plan_reuses_ancestry_until_reparent_or_retirement() {
        with_build_context(|ctx| {
            let first = Rect::build(ctx).unwrap();
            let second = Rect::build(ctx).unwrap();
            let mut owner = Rect::build(ctx).unwrap();
            ctx.add_child(first.id(), owner.id()).unwrap();
            assert!(ctx.scene.foreground_owners.plan(ctx.tree).is_none());
            ctx.register_foreground_owner(owner.id()).unwrap();

            let initial = ctx.scene.foreground_owners.plan(ctx.tree).unwrap();
            assert!(initial.contains(&first.id()));
            assert!(!initial.contains(&second.id()));
            ctx.register_foreground_owner(owner.id()).unwrap();
            let unchanged = ctx.scene.foreground_owners.plan(ctx.tree).unwrap();
            assert!(Rc::ptr_eq(&initial, &unchanged));

            ctx.add_child(second.id(), owner.id()).unwrap();
            let moved = ctx.scene.foreground_owners.plan(ctx.tree).unwrap();
            assert!(!moved.contains(&first.id()));
            assert!(moved.contains(&second.id()));
            owner.drop_widget(ctx).unwrap();
            assert!(ctx.scene.foreground_owners.plan(ctx.tree).is_none());
        });
    }
}
