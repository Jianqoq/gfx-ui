use crate::{
    app::SceneCtx,
    build::{SceneInfo, Widget},
    layout::StyleExt,
    semantics::AutomationBounds,
    utils::flags::common::CommonFlag,
};

pub fn update_scene<W: Widget + StyleExt>(
    ctx: &mut SceneCtx<'_>,
    widget: &mut W,
) -> crate::errors::Result<SceneInfo> {
    update_scene_with_offset(ctx, widget, [0.0; 2])
}

/// Apply a physical paint offset in the parent's coordinate space without changing Taffy layout.
pub(crate) fn update_scene_with_offset<W: Widget + StyleExt>(
    ctx: &mut SceneCtx<'_>,
    widget: &mut W,
    offset: [f32; 2],
) -> crate::errors::Result<SceneInfo> {
    ctx.enter_layout_root(widget.id());
    sync_paint_visibility(ctx, widget)?;
    sync_pointer_metadata(ctx, widget);
    widget.get_base_mut().set_parent_pos(ctx.parent_pos);
    crate::elements::geometry_reader::refresh_visibility(widget);
    if !widget.is_visible() {
        sync_hidden_semantics(ctx, widget);
        return Ok(SceneInfo {
            x: ctx.parent_pos.0,
            y: ctx.parent_pos.1,
        });
    }
    let id = widget.id();
    let node = ctx.tree.node(id)?;
    let taffy_layout = node.layout();
    let origin = node.location_in_parent();
    let (new_global_x, new_global_y) = (
        ctx.parent_pos.0 + origin.x + offset[0],
        ctx.parent_pos.1 + origin.y + offset[1],
    );
    let (new_width, new_height) = (taffy_layout.size.width, taffy_layout.size.height);
    let content_size = (
        taffy_layout.scrollable_overflow_rect.right(),
        taffy_layout.scrollable_overflow_rect.bottom(),
    );
    sync_scene_geometry(
        ctx,
        widget,
        (new_global_x, new_global_y),
        (new_width, new_height),
        content_size,
    )
}

/// Synchronize a leaf's owner-resolved rectangle without contributing that rectangle to Taffy's
/// content overflow. Coordinates are relative to `ctx.parent_pos`. The owner must keep the leaf's
/// layout footprint empty and prepare its style/visibility through `before_compute_layout`.
pub fn update_scene_rect<W: Widget + StyleExt>(
    ctx: &mut SceneCtx<'_>,
    widget: &mut W,
    rect: peniko::kurbo::Rect,
) -> crate::errors::Result<SceneInfo> {
    ctx.enter_layout_root(widget.id());
    sync_paint_visibility(ctx, widget)?;
    sync_pointer_metadata(ctx, widget);
    widget.get_base_mut().set_parent_pos(ctx.parent_pos);
    crate::elements::geometry_reader::refresh_visibility(widget);
    if !widget.is_visible() {
        sync_hidden_semantics(ctx, widget);
        return Ok(SceneInfo {
            x: ctx.parent_pos.0,
            y: ctx.parent_pos.1,
        });
    }
    let size = (rect.width() as f32, rect.height() as f32);
    sync_scene_geometry(
        ctx,
        widget,
        (
            ctx.parent_pos.0 + rect.x0 as f32,
            ctx.parent_pos.1 + rect.y0 as f32,
        ),
        size,
        size,
    )
}

fn sync_scene_geometry<W: Widget + StyleExt>(
    ctx: &mut SceneCtx<'_>,
    widget: &mut W,
    (new_global_x, new_global_y): (f32, f32),
    (new_width, new_height): (f32, f32),
    content_size: (f32, f32),
) -> crate::errors::Result<SceneInfo> {
    let id = widget.id();
    // Preserve logical subpixels through scene finalization. Flooring here leaves animated
    // right-anchored geometry a pixel behind until the exact endpoint and accumulates error
    // through nested origins. Rasterization, not layout, owns physical pixel coverage.
    let visible = widget.get_visible();
    let base = widget.get_base_mut();
    let had_visible_geometry = std::mem::replace(&mut base.hit_geometry_visible, true);
    base.set_motion_scope((ctx.motion_root == Some(id)).then(|| {
        crate::elements::base::MotionScope {
            transform: ctx.ancestor_transform,
            unprojected: ctx.unprojected_transform,
            collapsed: ctx.ancestor_collapsed,
            scale: ctx
                .projection_scale
                .filter(|(owner, _)| *owner == id)
                .map(|(_, scale)| scale),
        }
    }));
    let ancestor_changed =
        base.set_ancestor_presentation(ctx.ancestor_transform, ctx.ancestor_collapsed);
    base.set_content_size(content_size);
    let clips = crate::scene::positioning_clip::PositioningClips::child(
        id,
        ctx.positioning_clips.as_ref(),
        ctx.tree,
    );
    if !crate::scene::positioning_clip::same_chain(&base.positioning_clips, &clips) {
        base.positioning_clips = clips;
        ctx.scene.request_pointer_hover_refresh();
    }
    let size_changed = new_width != base.width || new_height != base.height;
    if size_changed {
        base.add_common_dirty(W::SIZE_DIRTY);
    }
    let position_moved =
        new_global_x != base.global_x || new_global_y != base.global_y || ancestor_changed;
    let position_changed = position_moved || base.is_common_dirty(W::POSITION_DIRTY);
    if position_changed {
        base.add_common_dirty(W::POSITION_DIRTY);
        if ctx.event_hooks.on_pos_update.contains_key(&id) {
            ctx.pos_updated_ids.push(id);
        }
    }

    // First registration is independent of geometry changes. A new zero-extent owner at (0,0)
    // still carries ancestry for portal semantics, availability and focus validation.
    if base.is_common_dirty(W::UNINITIALIZED | W::POSITION_DIRTY | W::SIZE_DIRTY) {
        base.global_x = new_global_x;
        base.global_y = new_global_y;
        base.set_size(new_width, new_height);
        ctx.scene
            .update(id, base.get_bubble_flags(), base.get_interaction(), visible);
    } else {
        sync_visibility(ctx.scene, id, visible);
    }
    if position_changed || !ctx.global_pos.contains_key(&id) {
        base.global_x = new_global_x;
        base.global_y = new_global_y;
        base.set_size(new_width, new_height);
        ctx.global_pos.insert(id, base.get_global_pos());
        ctx.layout_global_pos.insert(id, base.get_child_origin());
    }
    let transformed = base.is_common_dirty(CommonFlag::POINTER_TRANSFORM_DIRTY);
    base.remove_common_dirty(W::POSITION_DIRTY | CommonFlag::POINTER_TRANSFORM_DIRTY);
    let boundary = transformed || had_visible_geometry && (position_moved || size_changed);
    if !had_visible_geometry || position_changed || size_changed || boundary {
        // Layout publications can move a hit target without an input transaction. Its committed
        // geometry uses the existing coalesced hover refresh, including for owner-projected leaves.
        ctx.scene
            .request_hover_for_geometry_change(ctx.tree, id, || base.world_bounds(), boundary);
    }
    if base.exposes_semantics() {
        let world_bounds = base.world_bounds();
        ctx.scene.update_semantics(
            id,
            base.get_semantics(),
            AutomationBounds::new(
                world_bounds.x0 as f32,
                world_bounds.y0 as f32,
                world_bounds.width() as f32,
                world_bounds.height() as f32,
            ),
        );
    }
    ctx.record_presentation(id, base);
    let (x, y) = base.get_child_origin();
    crate::elements::geometry_reader::publish(widget, ctx.tree)?;
    Ok(SceneInfo { x, y })
}

fn sync_hidden_semantics(ctx: &mut SceneCtx<'_>, widget: &mut impl StyleExt) {
    let id = widget.id();
    let base = widget.get_base_mut();
    base.hit_geometry_visible = false;
    base.remove_common_dirty(CommonFlag::POINTER_TRANSFORM_DIRTY);
    sync_visibility(ctx.scene, id, widget.get_visible());
    // Name references can read live metadata from a hidden element that has never been painted.
    if let Some(metadata) = widget.get_base().get_semantics() {
        ctx.scene
            .update_semantics(id, Some(metadata), AutomationBounds::default());
    }
}

// Visibility-source replacement must update retained routing even when hidden geometry is skipped.
// Only replace changed handles; do not reinsert flags or clone interaction state on every frame.
fn sync_visibility(
    scene: &mut crate::app::Scene,
    id: crate::ids::ElementId,
    visible: crate::layout::visibility::Visibility,
) {
    if let Some(flags) = scene.flags.get_mut(&id)
        && (!flags.visible.self_visible.ptr_eq(&visible.self_visible)
            || flags.visible.parent_visible.as_ptr() != visible.parent_visible.as_ptr())
    {
        flags.visible = visible;
    }
}

fn sync_paint_visibility(ctx: &mut SceneCtx<'_>, widget: &mut impl Widget) -> anyhow::Result<()> {
    let id = widget.id();
    let base = widget.get_base_mut();
    base.paint_hidden =
        ctx.scene
            .resolve_paint_visibility(ctx.tree, id, base.authored_paint_visibility())?;
    Ok(())
}

// Cursor, availability and pointer policy do not change layout or paint. Consume their dirty bit at
// scene finalization so a stationary pointer is refreshed once after the committed frame.
fn sync_pointer_metadata<W: Widget>(ctx: &mut SceneCtx<'_>, widget: &mut W) {
    let base = widget.get_base_mut();
    if base.is_common_dirty(CommonFlag::POINTER_DIRTY) {
        base.remove_common_dirty(CommonFlag::POINTER_DIRTY);
        ctx.scene.request_pointer_hover_refresh();
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        build::{BuildContext, Widget},
        elements::Rect,
        layout::StyleExt,
        macros::component,
        prelude::{absolute, px, relative},
        testing::{semantic_snapshot, with_build_context},
    };

    #[component(hierarchy: root { child })]
    struct FractionalScene {
        #[child]
        root: Rect,
        #[child]
        child: Rect,
    }

    #[test]
    fn a_zero_extent_owner_at_the_origin_registers_before_descendant_semantics_and_focus() {
        with_build_context(|ctx| {
            let mut widget = FractionalScene::build(ctx).unwrap();
            widget
                .root
                .width(px(0.0))
                .height(px(0.0))
                .position(absolute())
                .inset_left(px(0.0))
                .inset_top(px(0.0));
            widget
                .child
                .width(px(20.0))
                .height(px(20.0))
                .position(absolute())
                .semantic_role(crate::semantics::SemanticRole::Button)
                .accessible_name("Portal control");
            widget.child.on_activated(ctx, |_| Ok(()));
            let snapshot = semantic_snapshot(&mut *widget, ctx, (300.0, 200.0)).unwrap();
            assert!(
                snapshot
                    .nodes
                    .iter()
                    .any(|n| n.name.as_deref() == Some("Portal control"))
            );
            ctx.scene.set_focus_root(widget.id());
            assert!(
                ctx.scene
                    .request_focus_with_visibility(ctx.tree, widget.child.id(), true)
            );
            assert_eq!(widget.root.get_size(), (0.0, 0.0));
        });
    }

    #[test]
    fn heading_metadata_is_part_of_semantic_snapshots_and_can_be_cleared() {
        with_build_context(|ctx| {
            let mut heading = Rect::build(ctx).unwrap();
            heading
                .width(px(200.0))
                .height(px(24.0))
                .semantic_role(crate::semantics::SemanticRole::Heading)
                .accessible_name("Dialog title")
                .semantic_heading_level(std::num::NonZeroUsize::new(2).unwrap());
            let snapshot = semantic_snapshot(&mut *heading, ctx, (200.0, 24.0)).unwrap();
            assert_eq!(snapshot.nodes[0].heading_level, Some(2));
            heading.semantics_handle().clear_heading_level();
            let snapshot = semantic_snapshot(&mut *heading, ctx, (200.0, 24.0)).unwrap();
            assert_eq!(snapshot.nodes[0].heading_level, None);
        });
    }

    #[test]
    fn scene_preserves_fractional_geometry_through_animation_endpoint() {
        with_build_context(|ctx: &mut BuildContext| {
            ctx.tree.disable_rounding();
            let mut widget = FractionalScene::build(ctx).unwrap();
            widget
                .root
                .position(relative())
                .width(px(120.0))
                .height(px(30.0));
            widget
                .child
                .position(absolute())
                .inset_right(px(0.0))
                .inset_top(px(-0.25))
                .height(px(15.5));
            // Flooring a near-integer origin kept the child one pixel behind until completion.
            for width in [41.1, 40.6, 40.1, 40.001, 40.0, 39.999, 40.0] {
                widget.child.width(px(width));
                semantic_snapshot(widget.as_mut(), ctx, (120.0, 30.0)).unwrap();
                let bounds = widget.child.get_base().world_bounds();
                assert!(
                    (bounds.x0 - (120.0 - width as f64)).abs() < 0.00002,
                    "{width}: {bounds:?}"
                );
                assert!((bounds.width() - width as f64).abs() < 0.00002);
                assert!((bounds.x1 - 120.0).abs() < 0.00002);
                assert_eq!(bounds.y0, -0.25);
                assert_eq!(bounds.height(), 15.5);
            }
        });
    }
    // A bound affine used to dirty primitive paint instead of the common position channel,
    // leaving EventCtx coordinates and on_pos_update stale after the first layout.
    #[test]
    fn reactive_transforms_publish_positions_once_without_taffy_layout_changes() {
        use crate::{scene::finalize::finalize_root_scene, var::StateCell};
        use peniko::kurbo::Affine;
        with_build_context(|ctx| {
            let application = StateCell::new(Affine::IDENTITY);
            let motion = StateCell::new(Affine::IDENTITY);
            let mut rect = Rect::build(ctx).unwrap();
            rect.width(px(40.0))
                .height(px(30.0))
                .translate(&application);
            rect.bind_interaction_transform(&motion);
            rect.on_pos_update(ctx, |_| Ok(()));
            let mut global = Default::default();
            let mut layout = Default::default();
            let mut redraw = false;
            for step in 0..5 {
                if step == 1 {
                    application.set(Affine::translate((5.0, 7.0)));
                }
                if step == 3 {
                    motion.set(Affine::translate((2.0, -1.0)));
                }
                rect.before_compute_layout(ctx, true).unwrap();
                ctx.compute_layout(rect.id(), (64.0, 64.0)).unwrap();
                let updates = finalize_root_scene(
                    rect.as_mut(),
                    ctx,
                    &mut global,
                    &mut layout,
                    false,
                    ctx.default_font,
                    &mut redraw,
                )
                .unwrap();
                assert_eq!(updates.contains(&rect.id()), matches!(step, 0 | 1 | 3));
                assert_eq!(global[&rect.id()], rect.get_base().get_global_pos());
                assert_eq!(layout[&rect.id()], rect.get_base().get_child_origin());
            }
        });
    }
}
