use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fmt,
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::{
    build::{
        BuildContext, Clippable, FrameWidget, Opacitable, Recording, RecordingResultExt,
        RecordingScopeExt, RenderCtx, SceneInfo, Widget,
    },
    elements::Rect,
    errors::{Result, TeardownErrors},
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::StyleExt,
    scene::scene_ctx::SceneCtx,
    var::StateCell,
};
use peniko::kurbo::Affine;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::elements::build::{
    ErasedWidgetTraceMutVisitor, WidgetSource, WidgetTrace, WidgetTraceCollect,
    WidgetTraceMutVisitor, WidgetTraceNode, WidgetTraceStructure, WidgetTraceTarget,
};

mod adapter;
mod host;
mod mutation;
mod order_plan;
mod order_snapshot;
pub use order_snapshot::DynChildOrder;
mod presentation;

#[cfg(test)]
mod tests;

use host::DynHostCore;
pub use mutation::{
    DynChildId, DynChildrenHandle, DynMutationBatch, DynMutationError, DynMutationOutcome,
    DynMutationPhase, DynMutationTicket, DynSlotHandle,
};
use mutation::{DynHostHandle, HostKind};
#[cfg(test)]
use order_plan::OrderPlan;

/// Ordered zero-to-many heterogeneous runtime children under one real layout root.
///
/// Each mounted child may remain an ordinary statically typed subtree internally. The host root
/// participates in layout, visibility, transforms, hit ancestry, and semantics; there is no
/// hostless or `display: contents` mode.
///
/// # Example
///
/// Mutations can depend on IDs reserved by earlier queued mutations. The renderer commits them in
/// submission order at the next eligible safe phase:
///
/// ```no_run
/// use gfx_ui::elements::{DynChildrenHandle, DynMutationError, Rect};
///
/// fn replace_then_remove(handle: &DynChildrenHandle) -> Result<(), DynMutationError> {
///     let (first, _) = handle.push::<Rect>()?;
///     let (replacement, _) = handle.replace::<Rect>(first)?;
///     let _removal = handle.remove(replacement)?;
///     Ok(())
/// }
/// ```
pub struct DynChildren {
    host: DynHostCore,
}

impl DynChildren {
    /// The actual painted host root; decoration does not introduce another layout element.
    pub fn surface(&self) -> &Rect {
        &self.host.root
    }
    /// Style the actual host background, border, radius or shadow without an extra wrapper.
    pub fn surface_mut(&mut self) -> &mut Rect {
        &mut self.host.root
    }

    /// Clip ordinary children to this host's resolved rounded surface bounds.
    ///
    /// The default is `false`, matching overflow-visible static composition. Portals and a
    /// child-source drag preview still escape the host clip, matching generated static components.
    pub fn clip_children(&mut self, clip_children: bool) -> &mut Self {
        self.host.set_clip_children(clip_children);
        self
    }

    /// Set whether the host's own runtime children participate in layout and presentation.
    /// Statically composed children keep their ordinary visibility. Hidden runtime children
    /// retain their identities, event registrations, and individual visibility declarations.
    pub fn mounted_children_visible(&mut self, visible: bool) -> &mut Self {
        if self.host.mounted_children_visible != visible {
            self.host.mounted_children_visible = visible;
            self.host.root.get_base().request_redraw();
        }
        self
    }

    /// Apply the surface opacity to the composed surface and all ordinary children.
    ///
    /// This scope crosses generated component aliases, including externally declared children.
    /// It retains overflow unless child clipping is configured separately.
    pub fn group_opacity(&mut self, enabled: bool) -> &mut Self {
        self.host.set_group_opacity(enabled);
        self
    }

    /// Paint descendant glyphs using a single gradient in this host's local coordinates.
    /// Authored text colors, SVGs, selection highlights and other paint remain independent.
    /// A live brush update requests paint only. Portals escape this ordinary paint scope.
    pub fn text_glyph_fill<'a>(
        &mut self,
        fill: impl Into<crate::var::VarArg<'a, Option<crate::text::TextGlyphFill>>>,
    ) -> &mut Self {
        self.host.set_text_glyph_fill(fill);
        self
    }

    /// Opt into a read-only committed-order projection, published before child preparation.
    /// No projection/list allocation is retained by hosts that do not request it. The snapshot
    /// publishes empty on retirement and does not react to foreground-only presentation changes.
    pub fn child_order_snapshot(&mut self) -> DynChildOrder {
        self.host
            .order_snapshot
            .get_or_insert_with(|| {
                DynChildOrder::new(self.host.children.iter().map(|child| child.id))
            })
            .clone()
    }

    /// Paint and hit-test this ordinary child in front without changing layout, semantics,
    /// keyboard order or identity. None, foreign and retired IDs use the authored painter order.
    /// This does not reorder the independent window portal pass. Changes request paint only.
    pub fn foreground_child(&mut self, source: &StateCell<Option<DynChildId>>) -> &mut Self {
        self.host.foreground = Some(presentation::ForegroundChild::new(
            source,
            self.host.root.get_base().get_redraw_signal(),
        ));
        self.host.root.get_base().request_redraw();
        self
    }
    /// Paint and hit-test these ordinary children last, in the given back-to-front order.
    /// Unlisted children retain authored order. Duplicate, foreign and retired IDs are ignored.
    /// Layout, semantic/Tab order, node identity and the independent portal pass stay unchanged.
    /// The index projection is cached until this source or committed child order changes.
    /// This replaces any previous single/multiple foreground binding; clear_foreground_child
    /// restores authored presentation order for either kind.
    pub fn foreground_children(
        &mut self,
        source: &crate::var::State<Vec<DynChildId>>,
    ) -> &mut Self {
        self.host.foreground = Some(presentation::ForegroundChild::multiple(
            source,
            self.host.root.get_base().get_redraw_signal(),
        ));
        self.host.root.get_base().request_redraw();
        self
    }

    /// Retire the presentation binding and restore authored paint/hit order.
    pub fn clear_foreground_child(&mut self) -> &mut Self {
        self.host.foreground = None;
        self.host.root.get_base().request_redraw();
        self
    }

    /// Present marked descendants above the ordinary children of this host.
    /// Sibling order is preserved within each tier. Nested native compositing
    /// layers and separate Portal passes retain their own presentation.
    pub fn foreground_scope(&mut self, enabled: bool) -> &mut Self {
        if self.host.foreground_scope.is_some() != enabled {
            self.host.foreground_scope = enabled.then(|| Rc::from([]));
            self.host.root.get_base().request_redraw();
        }
        self
    }

    /// Paint this surface and an externally composed child subtree around a local decoration.
    ///
    /// The child callback receives each phase under the ordinary child clip. The decoration is
    /// painted between them outside that clip, in this surface's existing presentation scope.
    /// The callbacks do not change layout, hit order, keyboard order or the portal pass.
    pub fn render_interleaved_children(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        mut draw_children: impl FnMut(&mut RenderCtx<'_>, ChildPaintPhase) -> Recording,
        decoration: impl FnOnce(&mut RenderCtx<'_>, &Rect) -> Recording,
    ) -> Recording {
        let id = self.id();
        if ctx.should_defer_drag_preview(id)
            || !self
                .get_base()
                .has_subtree_presentation_area(id)
                .recording()?
        {
            return Recording::Continue(());
        }
        ctx.with_pixel_snap_scope(self.get_base().pixel_snap_scope_enabled(), |ctx| {
            if !self.begin_subtree_presentation(ctx).recording()? {
                return Recording::Continue(());
            }
            let record = (|| {
                self.render(ctx)?;
                let before = ChildPaintPhase::BeforeDecoration;
                self.host
                    .with_child_clip(ctx, before.clip_slot(), |_, ctx| {
                        draw_children(ctx, before)
                    })?;
                decoration(ctx, self.surface())?;
                let after = ChildPaintPhase::AfterDecoration;
                self.host
                    .with_child_clip(ctx, after.clip_slot(), |_, ctx| draw_children(ctx, after))
            })();
            record.finish_scope(|| self.end_subtree_presentation(ctx))
        })
    }

    /// Paint the matching dynamic children in their normal order. The surface is painted once
    /// with the first phase. Existing atomic presentation scopes stay together.
    pub fn render_child_paint_phase(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        phase: ChildPaintPhase,
    ) -> Recording {
        let id = self.id();
        if ctx.should_defer_drag_preview(id)
            || !self
                .get_base()
                .has_subtree_presentation_area(id)
                .recording()?
        {
            return Recording::Continue(());
        }
        ctx.with_pixel_snap_scope(self.get_base().pixel_snap_scope_enabled(), |ctx| {
            self.host.render_paint_phase(ctx, phase)
        })
    }

    /// Return a cloneable UI-thread-local mutation handle for this host.
    pub fn handle(&self) -> DynChildrenHandle {
        DynChildrenHandle(DynHostHandle {
            state: Rc::clone(&self.host.state),
        })
    }

    /// Return the number of currently committed children.
    ///
    /// Queued reservations are not counted until their batch commits.
    pub fn len(&self) -> usize {
        self.host.len()
    }

    /// Return whether no child is currently committed.
    pub fn is_empty(&self) -> bool {
        self.host.len() == 0
    }

    /// Return whether `id` names a currently committed child of this host.
    pub fn contains(&self, id: DynChildId) -> bool {
        self.host.contains(id)
    }

    /// Iterate committed child IDs in layout and painter order.
    ///
    /// Queued reservations do not appear until their batch commits.
    pub fn child_ids(&self) -> impl Iterator<Item = DynChildId> + '_ {
        self.host.child_ids()
    }
}

/// One range of ordinary child painting around its parent's decoration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildPaintPhase {
    BeforeDecoration,
    AfterDecoration,
}

impl ChildPaintPhase {
    fn for_order((layer, positioned): (i32, bool)) -> Self {
        if layer > 0 || positioned {
            Self::AfterDecoration
        } else {
            Self::BeforeDecoration
        }
    }

    fn clip_slot(self) -> u32 {
        // The two retained clips share geometry but each opens around a disjoint paint range.
        match self {
            Self::BeforeDecoration => 34,
            Self::AfterDecoration => 35,
        }
    }
}

/// Zero-or-one heterogeneous runtime child under one real layout root.
///
/// This is the page/region replacement specialization of [`DynChildren`]. It preserves the same
/// real layout, hit, and visibility ancestry and uses the same batch, stable-ID, ticket, and
/// window-wide safe-phase mutation engine.
pub struct DynSlot {
    host: DynHostCore,
}

impl DynSlot {
    /// The actual painted host root; decoration does not introduce another layout element.
    pub fn surface(&self) -> &Rect {
        &self.host.root
    }
    /// Style the actual host background, border, radius or shadow without an extra wrapper.
    pub fn surface_mut(&mut self) -> &mut Rect {
        &mut self.host.root
    }

    /// Clip the ordinary child to this host's resolved rounded surface bounds.
    ///
    /// The default is `false`, matching overflow-visible static composition. Portals and a
    /// child-source drag preview still escape the host clip, matching generated static components.
    pub fn clip_children(&mut self, clip_children: bool) -> &mut Self {
        self.host.set_clip_children(clip_children);
        self
    }

    /// Apply the surface opacity to the composed surface and ordinary child subtree.
    ///
    /// This includes externally declared children and preserves ordinary overflow.
    pub fn group_opacity(&mut self, enabled: bool) -> &mut Self {
        self.host.set_group_opacity(enabled);
        self
    }

    /// Return a cloneable UI-thread-local mutation handle for this slot.
    pub fn handle(&self) -> DynSlotHandle {
        DynSlotHandle(DynHostHandle {
            state: Rc::clone(&self.host.state),
        })
    }

    /// Return the currently committed child's stable ID, when present.
    ///
    /// A queued reservation is not returned until its batch commits.
    pub fn child_id(&self) -> Option<DynChildId> {
        self.host.child_ids().next()
    }

    /// Whether no child is currently committed.
    pub fn is_empty(&self) -> bool {
        self.host.len() == 0
    }
}

macro_rules! impl_dynamic_host_widget {
    ($ty:ty, $kind:expr) => {
        // The host's actual Rect owns the opacity layer; using another wrapper would change
        // structural ancestry and miss statically authored siblings of runtime children.
        impl Opacitable for $ty {
            fn begin_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> Result<bool> {
                self.host.begin_opacity(ctx)
            }
            fn end_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> Result<()> {
                self.host.end_opacity(ctx)
            }
        }
        impl StyleExt for $ty {
            fn style_mut(&mut self) -> &mut crate::layout::Style {
                self.host.root.style_mut()
            }

            fn style(&self) -> &crate::layout::Style {
                self.host.root.style()
            }
        }

        impl Widget for $ty {
            const HAS_PORTALS: bool = true;

            fn root(&self) -> &impl Widget {
                self.host.root.as_ref()
            }

            fn root_mut(&mut self) -> &mut impl Widget {
                self.host.root.as_mut()
            }

            fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
                self.host.bind_interaction_transform(transform);
            }

            fn build(context: &mut BuildContext<'_>) -> Result<Box<Self>> {
                Ok(Box::new(Self {
                    host: DynHostCore::build(context, $kind)?,
                }))
            }

            fn before_compute_layout(
                &mut self,
                context: &mut BuildContext<'_>,
                parent_visible: bool,
            ) -> Result<bool> {
                self.host.before_compute_layout(context, parent_visible)
            }

            fn after_compute_layout(&mut self, context: &mut SceneCtx<'_>) -> Result<SceneInfo> {
                self.host.after_compute_layout(context)
            }

            fn begin_subtree_presentation(&mut self, ctx: &mut RenderCtx<'_>) -> Result<bool> {
                self.host.begin_presentation(ctx)
            }

            fn end_subtree_presentation(&mut self, ctx: &mut RenderCtx<'_>) -> Result<()> {
                self.host.end_presentation(ctx)
            }

            fn render(&mut self, context: &mut RenderCtx<'_>) -> Recording {
                self.host.render(context)
            }

            fn render_portals(&mut self, context: &mut RenderCtx<'_>) -> Recording {
                self.host.render_portals(context)
            }

            fn render_drag_preview(
                &mut self,
                context: &mut RenderCtx<'_>,
                source: ElementId,
            ) -> Recording<bool> {
                self.host.render_drag_preview(context, source)
            }

            fn render_drag_preview_companions(
                &mut self,
                context: &mut RenderCtx<'_>,
                source: ElementId,
            ) -> Recording {
                self.host.render_drag_preview_companions(context, source)
            }

            fn hit_test(
                &self,
                result: &mut BoxHitTestResult,
                pos: (f32, f32),
                clip_region: Option<&ClipRegion>,
            ) -> Result<bool> {
                self.host.hit_test(result, pos, clip_region)
            }

            fn hit_test_portals(
                &self,
                result: &mut BoxHitTestResult,
                pos: (f32, f32),
            ) -> Result<bool> {
                self.host.hit_test_portals(result, pos)
            }

            fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
                self.host.root.contains_point(pos)
            }

            fn drop_animations(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
                self.host.drop_animations(context)
            }

            fn drop_events(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
                self.host.drop_events(context)
            }

            fn drop_widget(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
                self.host.drop_widget(context)
            }
        }
    };
}

impl_dynamic_host_widget!(DynChildren, HostKind::Children);
impl_dynamic_host_widget!(DynSlot, HostKind::Slot);

macro_rules! impl_dynamic_host_trace {
    ($ty:ty) => {
        impl WidgetTraceNode for $ty {
            fn collect_widget_trace_children(
                &self,
                traces: &mut Vec<WidgetTrace>,
                current_trace: &str,
            ) {
                WidgetTraceCollect::collect_widget_trace_into(
                    self.host.root.as_ref(),
                    traces,
                    &format!("{current_trace}.root"),
                );
                for (index, child) in self.host.children.iter().enumerate() {
                    child.widget.collect_widget_trace(
                        traces,
                        &format!("{current_trace}.children[{index}]"),
                    );
                }
            }

            fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure) {
                structure.record_label("root");
                structure.record_widget(Widget::id(self.host.root.as_ref()));
                WidgetTraceNode::collect_widget_trace_structure(self.host.root.as_ref(), structure);
                structure.record_label("children");
                structure.record_len(self.host.children.len());
                for (index, child) in self.host.children.iter().enumerate() {
                    structure.record_index(index);
                    structure.record_key(&child.id);
                    structure.record_widget(child.root_id());
                    child.widget.collect_widget_trace_structure(structure);
                }
            }

            fn widget_trace_source(&self) -> WidgetSource {
                WidgetSource::new(file!(), line!(), column!())
            }

            fn visit_widget_trace_children_mut<V: WidgetTraceMutVisitor>(
                &mut self,
                visitor: &mut V,
            ) {
                WidgetTraceCollect::visit_widget_trace_mut(self.host.root.as_mut(), visitor);
                if visitor.is_complete() {
                    return;
                }

                struct Bridge<'a, V>(&'a mut V);

                impl<V: WidgetTraceMutVisitor> ErasedWidgetTraceMutVisitor for Bridge<'_, V> {
                    fn visit_erased(&mut self, widget: &mut dyn WidgetTraceTarget) -> bool {
                        self.0.visit_erased(widget)
                    }

                    fn is_complete(&self) -> bool {
                        self.0.is_complete()
                    }
                }

                let mut bridge = Bridge(visitor);
                for child in &mut self.host.children {
                    child.widget.visit_widget_trace_mut(&mut bridge);
                    if bridge.is_complete() {
                        break;
                    }
                }
            }
        }
    };
}

impl_dynamic_host_trace!(DynChildren);
impl_dynamic_host_trace!(DynSlot);
