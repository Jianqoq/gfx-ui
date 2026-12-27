use rustc_hash::FxHashMap;

use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    scene::scene_ctx::SceneCtx,
    text_sys::family::Family,
};

/// Finalize one laid-out root into the retained scene and semantic tree.
pub(crate) fn finalize_root_scene<W: Widget>(
    root: &mut W,
    build_context: &mut BuildContext<'_>,
    global_pos: &mut FxHashMap<ElementId, (f32, f32)>,
    layout_global_pos: &mut FxHashMap<ElementId, (f32, f32)>,
    show_caret: bool,
    default_font: Family,
    need_redraw: &mut bool,
) -> crate::errors::Result<Vec<ElementId>> {
    if crate::motion::finish_measurements(build_context, root.id())? {
        *need_redraw = true;
        return Ok(Vec::new());
    }
    let mut pending_pos_updates = Vec::new();
    root.after_compute_layout(&mut SceneCtx {
        parent_pos: (0.0, 0.0),
        ancestor_transform: peniko::kurbo::Affine::IDENTITY,
        ancestor_collapsed: false,
        viewport_clip: None,
        positioning_clips: None,
        unprojected_transform: None,
        projection_scale: None,
        motion_root: None,
        physical_root: None,
        presentation_capture: None,
        scene: build_context.scene,
        tree: build_context.tree,
        global_pos,
        layout_global_pos,
        pos_updated_ids: &mut pending_pos_updates,
        need_redraw,
        show_caret,
        font_system: build_context.font_system,
        default_font,
        event_hooks: build_context.event_hooks,
        command_registry: build_context.command_registry,
        motion_manager: build_context.motion_manager,
        caret_blink_timer: build_context.caret_blink_timer,
        redraw_signal: build_context.redraw_signal,
        scale_factor: build_context.scale_factor,
    })?;
    // Measurement-driven inputs can change during finalization. Reconcile their
    // value graph without advancing clocks or replaying queued animation commands.
    *need_redraw |= build_context.motion_manager.flush_motion_sources()?;
    Ok(pending_pos_updates)
}
