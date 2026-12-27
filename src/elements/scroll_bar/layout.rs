use crate::{app::SceneCtx, build::Widget, layout::layout::StyleExt, semantics::AutomationBounds};

/// Position a scrollbar-owned visual without feeding per-frame geometry back through Taffy.
///
/// Scroll geometry depends on measured viewport/content extents, so a second layout pass would be
/// both cyclic and wasteful. This mirrors the primitive scene synchronization contract directly.
pub(super) fn place_widget<W: Widget + StyleExt>(
    ctx: &mut SceneCtx<'_>,
    widget: &mut W,
    position: (f32, f32),
    size: (f32, f32),
    clear_size_dirty: bool,
) {
    let id = widget.id();
    let position = (position.0.floor(), position.1.floor());
    let size = (size.0.floor(), size.1.floor());
    let present = widget.is_visible();
    let visible = widget.get_visible();
    let base = widget.get_base_mut();
    let position_changed =
        position != (base.global_x, base.global_y) || base.is_common_dirty(W::POSITION_DIRTY);
    if position_changed {
        base.add_common_dirty(W::POSITION_DIRTY);
        if ctx.event_hooks.on_pos_update.contains_key(&id) {
            ctx.pos_updated_ids.push(id);
        }
    }
    if size != base.get_size() {
        base.add_common_dirty(W::SIZE_DIRTY);
    }
    base.global_x = position.0;
    base.global_y = position.1;
    base.set_size(size.0, size.1);

    if base.is_common_dirty(W::POSITION_DIRTY | W::SIZE_DIRTY) {
        ctx.scene
            .update(id, base.get_bubble_flags(), base.get_interaction(), visible);
    } else if let Some(flags) = ctx.scene.flags.get_mut(&id) {
        let ref_changed = !flags.visible.self_visible.ptr_eq(&visible.self_visible)
            || flags.visible.parent_visible.as_ptr() != visible.parent_visible.as_ptr();
        if ref_changed {
            flags.visible = visible;
        }
    }
    if position_changed || !ctx.global_pos.contains_key(&id) {
        ctx.global_pos.insert(id, base.get_global_pos());
        ctx.layout_global_pos.insert(id, base.get_child_origin());
    }
    base.remove_common_dirty(W::POSITION_DIRTY);
    if clear_size_dirty {
        base.remove_common_dirty(W::SIZE_DIRTY);
    }
    if present {
        ctx.record_presentation(id, base);
    }
    if base.exposes_semantics() {
        let bounds = base.world_bounds();
        ctx.scene.update_semantics(
            id,
            base.get_semantics(),
            AutomationBounds::new(
                bounds.x0 as f32,
                bounds.y0 as f32,
                bounds.width() as f32,
                bounds.height() as f32,
            ),
        );
    }
}
