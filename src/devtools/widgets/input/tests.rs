use std::rc::Rc;

use gfx_ui::{
    hit_test::result::BoxHitTestResult,
    interaction::{hit_test::rect::Rect as HitRect, spatial_index::Region},
    prelude::px,
    props::BorderRadius,
    testing::{semantic_snapshot, with_build_context},
};

use super::*;

const LONG_INPUT_VALUE: &str =
    "2024-01-01T00:00:00Z → 2025-01-01T00:00:00Z with additional content";
const BREAKABLE_LONG_INPUT_VALUE: &str =
    "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu";

fn configure_bounded_long_input(input: &mut Box<Input>) {
    input.setup_styles(()).unwrap();
    input
        .width(px(260.0))
        .height(px(28.0))
        .border(px(1.0))
        .pad_left(px(10.0))
        .pad_right(px(14.0));
    input.border_width(1.0);
    input.bg.translate(Affine::translate((37.0_f64, 19.0_f64)));
    input.value.set(LONG_INPUT_VALUE.into());
}

fn excluding_clip(point: (f32, f32)) -> ClipRegion {
    let x = point.0 + 1.0;
    let y = point.1 + 1.0;
    ClipRegion {
        region: Region {
            x,
            y,
            width: 1.0,
            height: 1.0,
            transform: Affine::IDENTITY,
            shape: Rc::new(HitRect::try_new(x, y, 1.0, 1.0, BorderRadius::all(0.0)).unwrap()),
        },
    }
}

#[test]
fn single_line_input_alignment_centers_text_on_the_cross_axis() {
    gfx_ui::testing::with_build_context(|ctx| {
        let mut input = Input::build(ctx).unwrap();
        input.before_compute_layout(ctx, true).unwrap();
        let style = ctx.tree.taffy_style(input.content_viewport.id()).unwrap();
        assert_eq!(style.align_items, taffy::AlignItems::SAFE_CENTER);
    });
}

#[test]
fn edit_handle_replaces_value_and_moves_the_caret_to_its_utf8_end() {
    let handle = InputEditHandle {
        value: State::new("a long query".to_string()),
        selection: gfx_ui::testing::with_build_context(|context| {
            Text::build(context).unwrap().selection_handle()
        }),
        preedit: State::new(Some("composition".to_string())),
        validation_error: State::new(Some("invalid".to_string())),
    };
    handle
        .selection
        .set(TextSelection::new(None, Some(Cursor::new(0, 12))));

    handle.replace_value("短".to_string());

    assert_eq!(handle.value.get_ref().as_str(), "短");
    assert_eq!(
        handle.selection.get().active(),
        Some(Cursor::new(0, "短".len()))
    );
    assert!(!handle.has_selection());
    assert!(handle.preedit.get_ref().is_none());
    assert!(handle.validation_error.get_ref().is_none());
}

#[test]
fn reactive_availability_updates_input_interaction() {
    with_build_context(|context| {
        let enabled = StateCell::new(false);
        let mut input = Input::build(context).unwrap();
        input.bind_enabled(&enabled);
        assert!(!input.bg.interaction_handle().is_enabled());

        enabled.set(true);
        assert!(input.bg.interaction_handle().is_enabled());
    });
}

#[test]
fn input_selection_is_the_selection_owned_and_painted_by_its_text() {
    with_build_context(|context| {
        let mut input = Input::build(context).unwrap();
        input.text.set_buffer("shared selection");
        input.selection.set(TextSelection::new(
            Some(Cursor::new(0, 0)),
            Some(Cursor::new(0, 6)),
        ));

        assert_eq!(input.text.selected_text().as_deref(), Some("shared"));
        assert!(input.selection.has_selection());
    });
}

#[test]
fn input_content_clip_reserves_asymmetric_horizontal_padding() {
    with_build_context(|context| {
        let mut input = Input::build(context).unwrap();
        configure_bounded_long_input(&mut input);

        semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

        let layout = context.tree.layout(input.bg.id()).unwrap();
        let clip = input.content_viewport.get_clip_region().unwrap();
        let [_, _, _, _, tx, _] = clip.region.transform.as_coeffs();
        let actual_left = tx as f32 + clip.region.x;
        let actual_right = actual_left + clip.region.width;
        let background_x = input.bg.get_base().get_global_pos().0;
        let expected_left = background_x + layout.border.left + layout.padding.left;
        let expected_right =
            background_x + layout.size.width - layout.border.right - layout.padding.right;

        assert_eq!(actual_left, expected_left);
        assert_eq!(actual_right, expected_right);
    });
}

#[test]
fn long_text_scroll_uses_the_content_viewport_extent() {
    with_build_context(|context| {
        let mut input = Input::build(context).unwrap();
        configure_bounded_long_input(&mut input);
        input.value.set(BREAKABLE_LONG_INPUT_VALUE.into());

        semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

        let controller = input.scroll_h.controller();
        assert_eq!(
            input.text.get_buffer().wrap(),
            gfx_ui::lib::cosmic_text::Wrap::None
        );
        let viewport_width = input.content_viewport.get_size().0;
        assert_eq!(controller.viewport_extent(), viewport_width);
        assert!(controller.content_extent() > controller.viewport_extent());
        assert_eq!(
            controller.max_offset(),
            controller.content_extent() - controller.viewport_extent()
        );

        let initial_viewport_x = input.content_viewport.get_base().get_global_pos().0;
        let initial_text_x = input.text.get_base().get_global_pos().0;
        assert!(controller.set_offset(controller.max_offset()).unwrap());
        let painted_offset = controller.offset();

        semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

        assert_eq!(
            input.content_viewport.get_base().get_global_pos().0,
            initial_viewport_x
        );
        assert_eq!(
            input.text.get_base().get_global_pos().0,
            initial_text_x - painted_offset
        );
    });
}

#[test]
fn caret_and_text_selection_share_the_content_viewport_clip() {
    with_build_context(|context| {
        let mut input = Input::build(context).unwrap();
        configure_bounded_long_input(&mut input);

        semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();
        input.selection.set(TextSelection::new(
            Some(Cursor::new(0, 0)),
            Some(Cursor::new(0, LONG_INPUT_VALUE.len())),
        ));
        semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

        assert_eq!(
            context.tree.parent(input.text.id()).unwrap(),
            Some(input.content_viewport.id())
        );
        assert_eq!(
            input.text.selected_text().as_deref(),
            Some(LONG_INPUT_VALUE)
        );

        let caret = input
            .selection
            .caret_rect(input.text.get_line_height(), 1.0)
            .unwrap();
        let caret_center = (caret.0 + caret.2 * 0.5, caret.1 + caret.3 * 0.5);
        let content_clip = input.content_viewport.get_clip_region().unwrap();
        assert!(
            !content_clip
                .region
                .contains_point(caret_center.0, caret_center.1)
        );
    });
}

#[test]
fn scrollbars_respect_an_inherited_clip() {
    with_build_context(|context| {
        let mut input = Input::build(context).unwrap();
        configure_bounded_long_input(&mut input);
        semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

        let origin = input.scroll_h.get_base().get_global_pos();
        let size = input.scroll_h.get_base().get_size();
        let point = (origin.0 + size.0 / 2.0, origin.1 + size.1 / 2.0);
        let mut direct_result = BoxHitTestResult::new();
        assert!(
            input
                .scroll_h
                .hit_test(&mut direct_result, point, None)
                .unwrap(),
            "fixture point must hit the active horizontal scrollbar"
        );

        let mut input_result = BoxHitTestResult::new();
        assert!(
            !input
                .hit_test(&mut input_result, point, Some(&excluding_clip(point)),)
                .unwrap(),
            "an Input must not replace the clip inherited from its parent"
        );
    });
}
