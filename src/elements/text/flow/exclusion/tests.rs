use super::*;
use crate::{
    build::{BuildContext, Widget},
    elements::Text,
    layout::StyleExt,
    prelude::px,
    testing::{semantic_snapshot, with_build_context},
    text::{Family, TextAlign},
};

fn fixture(ctx: &mut BuildContext, source: &str, width: f32) -> Box<Text> {
    ctx.font_system
        .db_mut()
        .load_font_data(include_bytes!("../../../../../tests/fonts/Inter.ttf").to_vec());
    let mut text = Text::build(ctx).unwrap();
    text.text(source.to_owned())
        .family(Family::Name("Inter"))
        .font_size(14.0)
        .line_height(20.0)
        .width(px(width));
    text
}

fn verify(text: &mut Text, ctx: &mut BuildContext) {
    semantic_snapshot(text, ctx, (400.0, 240.0)).unwrap();
}

fn rows(text: &Text) -> Vec<(String, f32, f32, f32)> {
    text.with_prepared_layout(|view| {
        view.runs()
            .map(|run| {
                let start = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                let end = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
                let left = run.glyphs.iter().map(|g| g.x).fold(f32::INFINITY, f32::min);
                let right = run
                    .glyphs
                    .iter()
                    .map(|g| g.x + g.w)
                    .fold(f32::NEG_INFINITY, f32::max);
                (
                    run.text[start..end].trim().to_owned(),
                    left,
                    right,
                    run.line_top,
                )
            })
            .collect()
    })
    .unwrap()
}

#[test]
fn occupied_rows_reflow_only_until_clear_and_keep_source_indices() {
    for direction in [TextAlignDirection::Ltr, TextAlignDirection::Rtl] {
        with_build_context(|ctx| {
            let mut text = fixture(ctx, "Blue attachment", 102.0);
            text.align(TextAlign::Start).align_direction(direction);
            text.wrap_around_start(Some(TextWrapExclusion {
                width: 16.0,
                height: 16.0,
                direction,
            }));
            let selection = text.selection_handle();
            verify(&mut text, ctx);
            let rows = rows(&text);
            assert_eq!(
                rows.iter()
                    .map(|(s, _, _, _)| s.as_str())
                    .collect::<Vec<_>>(),
                ["Blue", "attachment"]
            );
            assert_eq!([rows[0].3, rows[1].3], [0.0, 20.0]);
            if direction == TextAlignDirection::Ltr {
                assert_eq!([rows[0].1, rows[1].1], [16.0, 0.0]);
            } else {
                assert!((rows[0].2 - 86.0).abs() < 0.01, "{rows:?}");
                assert!((rows[1].2 - 102.0).abs() < 0.01, "{rows:?}");
            }
            assert_eq!(text.get_size(), (102.0, 40.0));
            let x = rows[1].1 + 1.0;
            assert_eq!(selection.collapse_at(x, 30.0).unwrap().index, 5);
            selection.select_all();
            assert_eq!(
                selection.selected_text().as_deref(),
                Some("Blue attachment")
            );

            text.wrap_around_start(None);
            verify(&mut text, ctx);
            assert_eq!(
                selection.selected_text().as_deref(),
                Some("Blue attachment")
            );
        });
    }
}

#[test]
fn unbreakable_text_that_cannot_fit_starts_at_the_box_bottom() {
    with_build_context(|ctx| {
        let mut text = fixture(ctx, "attachment", 80.0);
        text.wrap_around_start(Some(TextWrapExclusion {
            width: 16.0,
            height: 16.0,
            direction: TextAlignDirection::Ltr,
        }));
        verify(&mut text, ctx);
        let actual = rows(&text);
        assert_eq!(actual.len(), 2, "{actual:?}");
        assert!(actual[0].0.is_empty());
        assert_eq!(
            (actual[1].0.as_str(), actual[1].1, actual[1].3),
            ("attachment", 0.0, 16.0)
        );
        assert_eq!(text.get_size(), (80.0, 36.0));
    });
}

#[test]
fn the_same_exclusion_crosses_a_hard_paragraph_boundary() {
    with_build_context(|ctx| {
        let mut text = fixture(ctx, "Blue\nBlue\nattachment", 102.0);
        text.wrap_around_start(Some(TextWrapExclusion {
            width: 16.0,
            height: 32.0,
            direction: TextAlignDirection::Ltr,
        }));
        verify(&mut text, ctx);
        let actual = rows(&text);
        assert_eq!(
            actual
                .iter()
                .map(|r| (r.0.as_str(), r.1, r.3))
                .collect::<Vec<_>>(),
            [
                ("Blue", 16.0, 0.0),
                ("Blue", 16.0, 20.0),
                ("attachment", 0.0, 40.0)
            ]
        );
    });
}
