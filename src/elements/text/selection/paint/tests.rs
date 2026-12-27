//! Paint domains differ from logical range boxes; widths remain source-derived.
use super::*;
use crate::{
    build::Widget,
    elements::{Text, TextSelection},
    layout::StyleExt,
    prelude::px,
    testing::{semantic_snapshot, with_build_context},
    text::{Family, TextWrap},
};

fn text(ctx: &mut crate::build::BuildContext, source: &str, line: f32) -> Box<Text> {
    ctx.font_system
        .db_mut()
        .load_font_data(include_bytes!("../../../../../tests/fonts/Inter.ttf").to_vec());
    let mut text = Text::build(ctx).unwrap();
    text.text(source.to_owned())
        .family(Family::Name("Inter"))
        .font_size(14.)
        .line_height(line)
        .width(px(200.))
        .wrap(TextWrap::WordOrGlyph);
    text.selection_handle();
    semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
    let handle = text.selection_handle();
    handle.select_all();
    handle.set_visible(true);
    semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
    text
}
fn reading(text: &mut Text) -> PaintReading {
    let handle = text.selection_handle();
    handle.select_all();
    handle.set_visible(true);
    PaintReading::new(
        &handle,
        Rect::new(0., 0., 200., 200.),
        TextOverflow::Visible,
        1.,
        Placement::default(),
        None,
        None,
    )
}
#[test]
fn selected_empty_lines_and_hard_breaks_have_a_source_font_space_gap() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "MMMM\n\nWWWW", 24.);
        let logical = text
            .range_geometry(TextSelection::new(
                Some(cosmic_text::Cursor::new(0, 0)),
                Some(cosmic_text::Cursor::new(2, 4)),
            ))
            .unwrap();
        let paint = reading(&mut text);
        assert_eq!(
            paint.rects.len(),
            3,
            "the selected empty line lost its background"
        );
        assert!(paint.rects[1].width() > 0.);
        assert!(
            paint.rects[0].width() > logical.rects[0].2 as f64,
            "a continued row needs one shaped space"
        );
    });
}
#[test]
fn tight_leading_selection_covers_font_overflow_without_changing_range_geometry() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "MMMM office", 10.);
        let paint = reading(&mut text);
        let logical = text.selection_handle().selection_rects();
        assert_eq!(logical[0].3, 10.);
        assert!(
            paint.rects[0].height() > 10.,
            "font overflow is not a logical line-box height change"
        );
        assert!(paint.rects[0].y0 < 0.);
    });
}

#[test]
fn font_box_switch_is_paint_only_and_reuses_prepared_rows_and_glyphs() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "office", 32.);
        let handle = text.selection_handle();
        let logical = handle.selection_rects();
        let glyphs = text
            .with_prepared_layout(|v| v.runs().next().unwrap().glyphs.as_ptr())
            .unwrap();
        let revision = text.flow.borrow().revision();
        let line = reading(&mut text).rects;
        let font = text
            .inline_range_geometry(handle.get(), ctx.font_system)
            .unwrap()
            .rects[0];
        handle.set_paint_box(super::super::geometry::TextSelectionBox::Font);
        let painted = reading(&mut text).rects;
        assert_eq!(painted[0].height(), f64::from(font.3));
        assert!(painted[0].height() < line[0].height());
        assert_eq!(handle.selection_rects(), logical);
        assert!(!text.props.base.is_common_dirty(Text::LAYOUT_DIRTY));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(text.flow.borrow().revision(), revision);
        assert_eq!(
            text.with_prepared_layout(|v| v.runs().next().unwrap().glyphs.as_ptr())
                .unwrap(),
            glyphs
        );
    });
}
#[test]
fn newline_only_selection_has_a_gap_but_does_not_select_the_next_row() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "MMMM\nWWWW", 24.);
        let handle = text.selection_handle();
        handle.set(TextSelection::new(
            Some(cosmic_text::Cursor::new(0, 4)),
            Some(cosmic_text::Cursor::new(1, 0)),
        ));
        let paint = PaintReading::new(
            &handle,
            Rect::new(0., 0., 200., 200.),
            TextOverflow::Visible,
            1.,
            Placement::default(),
            None,
            None,
        );
        assert_eq!(paint.rects.len(), 1);
        assert!(paint.rects[0].x0 > 40.);
        assert!(paint.rects[0].width() > 0. && paint.rects[0].width() < 10.);
        assert_eq!(handle.selected_text().as_deref(), Some("\n"));
    });
}
#[test]
fn a_range_starting_at_a_soft_wrap_does_not_leave_a_gap_on_the_previous_row() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "MMMM office MMMM office", 24.);
        text.width(px(110.));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let end = text
            .with_prepared_layout(|v| {
                v.runs()
                    .nth(1)
                    .unwrap()
                    .glyphs
                    .iter()
                    .map(|g| g.start)
                    .min()
                    .unwrap()
            })
            .unwrap();
        let handle = text.selection_handle();
        handle.set(TextSelection::new(
            Some(cosmic_text::Cursor::new(0, end)),
            Some(cosmic_text::Cursor::new(0, 23)),
        ));
        let paint = PaintReading::new(
            &handle,
            Rect::new(0., 0., 200., 200.),
            TextOverflow::Visible,
            1.,
            Placement::default(),
            None,
            None,
        );
        assert!(!paint.rects.is_empty());
        assert!(paint.rects.iter().all(|r| r.y0 >= 24.));
    });
}
#[test]
fn paint_cache_retires_immediately_when_source_changes_and_prepares_again_on_the_next_frame() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "old source\n\nlast", 24.);
        assert_eq!(reading(&mut text).rects.len(), 3);
        text.set_buffer("new");
        let handle = text.selection_handle();
        handle.select_all();
        assert!(
            PaintReading::new(
                &handle,
                Rect::new(0., 0., 200., 200.),
                TextOverflow::Visible,
                1.,
                Placement::default(),
                None,
                None,
            )
            .rects
            .is_empty()
        );
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(reading(&mut text).rects.len(), 1);
        assert_eq!(handle.selected_text().as_deref(), Some("new"));
    });
}
#[test]
fn hidden_collapsed_invalid_and_singular_ranges_never_publish_old_paint() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "é\nok", 24.);
        let handle = text.selection_handle();
        let get = || {
            PaintReading::new(
                &handle,
                Rect::new(0., 0., 200., 200.),
                TextOverflow::Visible,
                1.,
                Placement::default(),
                None,
                None,
            )
            .rects
        };
        assert!(!get().is_empty());
        handle.set_visible(false);
        assert!(get().is_empty());
        handle.set_visible(true);
        handle.collapse_to_start();
        assert!(get().is_empty());
        handle.set(TextSelection::new(
            Some(cosmic_text::Cursor::new(0, 1)),
            Some(cosmic_text::Cursor::new(1, 2)),
        ));
        assert!(
            get().is_empty(),
            "invalid UTF-8 must not recover an old selection"
        );
        handle.select_all();
        handle.set_presentation(Affine::IDENTITY, None);
        assert!(get().is_empty());
    });
}
#[test]
fn reversed_selection_has_the_same_paint_and_selected_source() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "MMMM\n\nWWWW", 24.);
        let forward = reading(&mut text).rects;
        let handle = text.selection_handle();
        let range = handle.get();
        handle.set(TextSelection::new(range.active(), range.anchor()));
        let reversed = PaintReading::new(
            &handle,
            Rect::new(0., 0., 200., 200.),
            TextOverflow::Visible,
            1.,
            Placement::default(),
            None,
            None,
        );
        assert_eq!(forward, reversed.rects);
        assert_eq!(handle.selected_text().as_deref(), Some("MMMM\n\nWWWW"));
    });
}
#[test]
fn paint_edges_use_nearest_device_pixels_at_fractional_dpi() {
    let rect = Rect::new(13.015625, 19.25, 18.21875, 38.5);
    for scale in [1., 1.25, 1.5, 2.] {
        let result = snap(rect, scale);
        for edge in [result.x0, result.y0, result.x1, result.y1] {
            assert!((edge * scale - (edge * scale).round()).abs() < 1e-9);
        }
        assert!((result.x0 - rect.x0).abs() <= 0.5 / scale);
        assert!((result.y1 - rect.y1).abs() <= 0.5 / scale);
    }
    assert_eq!(snap(rect, 1.), Rect::new(13., 19., 18., 39.));
}
#[test]
fn selected_continuations_respect_the_callers_overflow_clip() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "MMMM\n\nWWWW", 24.);
        let handle = text.selection_handle();
        let clip = Rect::new(2., 3., 40., 45.);
        let clipped = PaintReading::new(
            &handle,
            clip,
            TextOverflow::Clip,
            1.,
            Placement::default(),
            None,
            None,
        );
        assert_eq!(clipped.rects.len(), 2);
        assert!(
            clipped
                .rects
                .iter()
                .all(|r| r.x0 >= clip.x0 && r.x1 <= clip.x1 && r.y0 >= clip.y0 && r.y1 <= clip.y1)
        );
    });
}

#[test]
fn preserved_hanging_spaces_are_selected_before_the_soft_wrap_gap() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "MMMM office MMMM office", 19.25);
        text.width(px(119.625));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let handle = text.selection_handle();
        let all = PaintReading::new(
            &handle,
            Rect::new(0., 0., 200., 200.),
            TextOverflow::Visible,
            1.,
            Placement::default(),
            None,
            None,
        );
        assert_eq!(all.rects.len(), 2);
        assert_eq!(
            all.rects[0].x1, 100.,
            "preserved trailing space and the continuation gap are distinct"
        );
        handle.set(TextSelection::new(
            Some(cosmic_text::Cursor::new(0, 11)),
            Some(cosmic_text::Cursor::new(0, 12)),
        ));
        let space = PaintReading::new(
            &handle,
            Rect::new(0., 0., 200., 200.),
            TextOverflow::Visible,
            1.,
            Placement::default(),
            None,
            None,
        );
        assert_eq!(space.rects.len(), 1);
        assert_eq!((space.rects[0].x0, space.rects[0].x1), (92., 96.));
        assert_eq!(handle.selected_text().as_deref(), Some(" "));
    });
}

#[test]
fn selection_paint_fits_the_shifted_glyph_origin_without_moving_source_geometry() {
    with_build_context(|ctx| {
        let mut text = text(ctx, "MMMM", 24.);
        let handle = text.selection_handle();
        let content = Rect::new(0., 0., 200., 200.);
        let source = handle.selection_rects();
        let shifted = PaintReading::new(
            &handle,
            content,
            TextOverflow::Visible,
            1.,
            Placement {
                glyph_x_phase: 0.5,
                ..Placement::default()
            },
            None,
            None,
        );
        let clipped = PaintReading::new(
            &handle,
            content,
            TextOverflow::Clip,
            1.,
            Placement {
                glyph_x_phase: -0.5,
                ..Placement::default()
            },
            None,
            None,
        );

        assert_eq!(shifted.rects[0].x0, 1.0);
        assert_eq!(clipped.rects[0].x0, 0.0);
        assert_eq!(handle.selection_rects(), source);
    });
}

#[test]
fn selected_only_underline_follows_the_prepared_baseline_and_clips_to_content() {
    use crate::{Color, text::TextUnderline};

    with_build_context(|ctx| {
        let mut text = text(ctx, "MMM MMM MMM", 24.);
        let handle = text.selection_handle();
        handle.set(TextSelection::new(
            Some(cosmic_text::Cursor::new(0, 4)),
            Some(cosmic_text::Cursor::new(0, 7)),
        ));
        let baseline = text
            .with_prepared_layout(|layout| layout.runs().next().unwrap().line_y)
            .unwrap();
        let stroke = TextUnderlinePaint {
            underline: TextUnderline::new(4., 2.).unwrap(),
            color: Color::rgb(240, 140, 0),
        };
        let read = |overflow, content| {
            PaintReading::new(
                &handle,
                content,
                overflow,
                1.,
                Placement::default(),
                None,
                Some(stroke),
            )
        };
        let visible = read(TextOverflow::Visible, Rect::new(0., 0., 200., 200.));
        assert!(visible.foreground.is_none());
        let ink = visible.decoration.unwrap();
        assert_eq!(ink.color, stroke.color);
        assert_eq!(ink.rects.len(), 1);
        let rect = ink.rects[0];
        assert_eq!(
            (rect.y0, rect.y1),
            (f64::from(baseline) + 4., f64::from(baseline) + 6.)
        );
        assert_eq!(
            (rect.x0, rect.x1),
            (visible.rects[0].x0, visible.rects[0].x1)
        );
        let clip = Rect::new(rect.x0 + 2., 0., rect.x1 - 2., rect.y1 - 1.);
        let clipped = read(TextOverflow::Clip, clip).decoration.unwrap();
        assert_eq!(clipped.rects.as_slice(), &[rect.intersect(clip)]);
        handle.set_visible(false);
        assert!(read(TextOverflow::Visible, clip).decoration.is_none());
        assert_eq!(handle.selected_text().as_deref(), Some("MMM"));
    });
}

#[test]
fn a_selected_line_break_keeps_its_background_without_extending_the_underline() {
    use crate::{Color, text::TextUnderline};

    with_build_context(|ctx| {
        let mut text = text(ctx, "MM\n\nMM", 24.);
        let handle = text.selection_handle();
        let paint = PaintReading::new(
            &handle,
            Rect::new(0., 0., 200., 200.),
            TextOverflow::Visible,
            1.,
            Placement::default(),
            None,
            Some(TextUnderlinePaint {
                underline: TextUnderline::new(2., 2.).unwrap(),
                color: Color::RED,
            }),
        );
        assert_eq!(paint.rects.len(), 3);
        let ink = paint.decoration.unwrap();
        assert_eq!(ink.rects.len(), 2);
        assert!(ink.rects[0].x1 < paint.rects[0].x1);
        assert_eq!(ink.rects[1].x1, paint.rects[2].x1);
    });
}
