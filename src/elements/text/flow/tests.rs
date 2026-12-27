use super::*;
use crate::{
    Color,
    build::{BuildContext, Widget},
    elements::{Rect, Text, TextSelection},
    layout::StyleExt,
    prelude::px,
    testing::{semantic_snapshot, with_build_context},
    text::{Family, TextAlign, TextAlignDirection, TextStyle, TextWrap},
    var::State,
};
use cosmic_text::Cursor;
use std::num::NonZeroUsize;

const SOURCE: &str = "No tasks to show right now. Add a task to get started.";
fn frame(text: &mut Text, ctx: &mut BuildContext) {
    semantic_snapshot(text, ctx, (400.0, 240.0)).unwrap();
}
fn setup(ctx: &mut BuildContext) -> Box<Text> {
    ctx.font_system
        .db_mut()
        .load_font_data(include_bytes!("../../../../tests/fonts/Inter.ttf").to_vec());
    let mut text = Text::build(ctx).unwrap();
    text.text(SOURCE.to_owned())
        .family(Family::Name("Inter"))
        .font_size(14.0)
        .line_height(22.75)
        .width(px(260.0))
        .wrap_style(TextWrapStyle::Balance);
    text
}
fn strings(text: &Text) -> Vec<String> {
    text.with_prepared_layout(|view| {
        view.runs()
            .map(|run| {
                let start = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                let end = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
                run.text[start..end].trim().to_owned()
            })
            .collect()
    })
    .unwrap()
}

#[cfg(target_os = "windows")]
#[test]
fn mixed_font_rtl_punctuation_is_between_the_words_in_prepared_layout() {
    use crate::text::{RichText, TextDirection, TextSpan};

    with_build_context(|ctx| {
        const CONTENT: &str = "Options الحساب / الحساب · Details";
        for direction in [TextDirection::Ltr, TextDirection::Rtl] {
            for wrap in [TextWrap::Word, TextWrap::None, TextWrap::Glyph] {
                let spans = ["Options ", "الحساب", " / ", "الحساب", " · Details"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, value)| {
                        let mut span = TextSpan::new(value);
                        span.metadata = index;
                        if index == 2 {
                            span.style.family = Some(Family::Name("Consolas"));
                        }
                        span
                    });
                let mut text = Text::build(ctx).unwrap();
                text.family(Family::Name("Arial"))
                    .font_size(16.)
                    .line_height(22.)
                    .width(px(400.))
                    .direction(direction)
                    .rich_text(RichText::new(spans).unwrap());
                text.wrap(wrap);
                frame(&mut text, ctx);
                text.with_prepared_layout(|view| {
                    let mut runs = view.runs();
                    let row = runs.next().unwrap();
                    assert_eq!(row.text, CONTENT);
                    let mut left = [f32::INFINITY; 5];
                    let mut right = [f32::NEG_INFINITY; 5];
                    for glyph in row.glyphs {
                        assert_ne!(glyph.glyph_id, 0);
                        if !row.text[glyph.start..glyph.end].trim().is_empty() {
                            let part = glyph.metadata;
                            left[part] = left[part].min(glyph.x);
                            right[part] = right[part].max(glyph.x + glyph.w);
                        }
                    }
                    assert!(
                        right[3] <= left[2] + 0.01 && right[2] <= left[1] + 0.01,
                        "{direction:?}, {wrap:?}: left={left:?}, right={right:?}"
                    );
                    assert!(runs.next().is_none());
                    let slash = CONTENT.find('/').unwrap();
                    let hit = tileink::text_hit_runs(
                        view.runs(),
                        (left[2] + right[2]) * 0.5,
                        row.line_top + row.line_height * 0.5,
                    )
                    .unwrap();
                    assert_eq!(hit.line, 0);
                    assert!((slash..=slash + 1).contains(&hit.index));
                })
                .unwrap();
                let selection = text.selection_handle();
                selection.select_all();
                assert_eq!(selection.selected_text().as_deref(), Some(CONTENT));
            }
        }
    });
}

#[test]
fn mixed_inline_leading_sets_the_measured_row_and_preserves_the_following_row() {
    use crate::text::{RichText, TextLineHeight, TextSpan, TextSpanStyle, TextWeight};

    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.line_height(28.).wrap_style(TextWrapStyle::Auto);
        for (size, leading, expected_row) in [
            (14., TextLineHeight::Pixels(28.), (28., 19.)),
            (22., TextLineHeight::Pixels(28.), (31., 22.)),
            (22., TextLineHeight::Multiple(2.), (44., 30.)),
        ] {
            let mut big = TextSpan::new("BIG");
            big.style = TextSpanStyle {
                font_size: Some(size),
                line_height: Some(leading),
                weight: Some(TextWeight::BOLD),
                ..Default::default()
            };
            text.rich_text(
                RichText::new([TextSpan::new("small "), big, TextSpan::new(" small\nplain")])
                    .unwrap(),
            );
            frame(&mut text, ctx);
            let rows = text
                .with_prepared_layout(|view| {
                    view.runs()
                        .map(|run| (run.line_top, run.line_height, run.line_y - run.line_top))
                        .collect::<Vec<_>>()
                })
                .unwrap();
            assert_eq!(
                rows,
                [
                    (0., expected_row.0, expected_row.1),
                    (expected_row.0, 28., 19.),
                ]
            );
            let selection = text.selection_handle();
            selection.select_all();
            assert_eq!(
                selection.selected_text().as_deref(),
                Some("small BIG small\nplain")
            );
        }
    });
}

#[test]
fn balance_scores_breaks_that_cannot_be_produced_by_one_narrower_width() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let source =
            "Keep track of important changes and review the full activity log before leaving.";
        text.text(source.to_owned()).width(px(128.0));
        frame(&mut text, ctx);
        // From the installed Chromium Alert at 128px. Choosing four locally
        // full intermediate rows leaves the final word stranded.
        assert_eq!(
            strings(&text),
            [
                "Keep track of",
                "important changes",
                "and review the",
                "full activity log",
                "before leaving."
            ]
        );
        let buffer = text.get_buffer();
        assert_eq!(buffer.lines[0].text(), source);
        assert_eq!(buffer.lines[0].layout_opt().unwrap().len(), 5);
        assert_eq!(text.get_size().0, 128.0);
    });
}

#[test]
fn balance_stops_after_six_rows_like_the_chromium_source() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let sentence =
            "Keep track of important changes and review the full activity log before leaving.";
        let source = format!("{sentence} {sentence}");
        text.text(source.clone())
            .width(px(176.0))
            .wrap_style(TextWrapStyle::Auto);
        frame(&mut text, ctx);
        let greedy = strings(&text);
        assert_eq!(greedy.len(), 7);

        // Chromium keeps the original seven rows and balances the same source at six rows.
        text.wrap_style(TextWrapStyle::Balance);
        frame(&mut text, ctx);
        assert_eq!(strings(&text), greedy);
        assert!(!text.flow.borrow().has_projection());
        text.width(px(216.0));
        frame(&mut text, ctx);
        assert_eq!(
            strings(&text),
            [
                "Keep track of important",
                "changes and review the full",
                "activity log before leaving.",
                "Keep track of important",
                "changes and review the full",
                "activity log before leaving.",
            ]
        );
        assert_eq!(text.get_buffer().lines[0].text(), source);
    });
}

const PRETTY_SOURCE: &str =
    "The alert description has enough text to wrap and needs to avoid a short ending.";
const PRETTY_ROWS: [&str; 4] = [
    "The alert description",
    "has enough text to wrap",
    "and needs to avoid a",
    "short ending.",
];

#[test]
fn pretty_rows_reflow_the_chromium_orphan_example_without_rewriting_source() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.text(PRETTY_SOURCE.to_owned())
            .width(px(168.0))
            .wrap_style(TextWrapStyle::Auto);
        frame(&mut text, ctx);
        assert_eq!(strings(&text).last().map(String::as_str), Some("ending."));

        text.wrap_style(TextWrapStyle::Pretty);
        frame(&mut text, ctx);
        assert_eq!(strings(&text), PRETTY_ROWS);
        assert_eq!(text.get_size().0, 168.0);
        assert_eq!(text.get_buffer().lines[0].text(), PRETTY_SOURCE);
        let end = text
            .with_prepared_layout(|view| {
                let row = view.runs().last().unwrap();
                let glyph = &row.glyphs[0];
                (
                    glyph.start,
                    glyph.x + 0.25,
                    row.line_top + row.line_height / 2.,
                )
            })
            .unwrap();
        let selection = text.selection_handle();
        assert_eq!(selection.collapse_at(end.1, end.2).unwrap().index, end.0);
        selection.select_all();
        assert_eq!(selection.selected_text().as_deref(), Some(PRETTY_SOURCE));
    });
}

#[test]
fn pretty_preserves_the_greedy_prefix_and_forced_paragraph_boundary() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let source = "Several updates are ready. Open the account settings to review all of the changes now.\r\nShort.";
        text.text(source.to_owned())
            .width(px(120.0))
            .wrap_style(TextWrapStyle::Pretty);
        frame(&mut text, ctx);
        assert_eq!(
            strings(&text),
            [
                "Several updates",
                "are ready. Open",
                "the account",
                "settings to",
                "review all of the",
                "changes now.",
                "Short."
            ]
        );
        text.with_prepared_layout(|prepared| {
            for (run, original) in prepared
                .runs()
                .take(2)
                .zip(prepared.buffer().lines[0].layout_opt().unwrap())
            {
                assert_eq!(run.glyphs.as_ptr(), original.glyphs.as_ptr());
            }
        })
        .unwrap();
        assert_eq!(
            text.get_buffer().lines[0].ending(),
            cosmic_text::LineEnding::CrLf
        );
        assert_eq!(text.get_buffer().lines[1].text(), "Short.");
    });
}

#[test]
fn pretty_leaves_a_compact_last_row_with_multiple_words_unchanged() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.width(px(260.0)).wrap_style(TextWrapStyle::Pretty);
        frame(&mut text, ctx);
        assert_eq!(
            strings(&text),
            ["No tasks to show right now. Add a task", "to get started."]
        );
        assert!(!text.flow.borrow().has_projection());
    });
}

#[test]
fn balanced_rows_drive_hit_caret_selection_copy_and_stable_paint_changes() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let selection = text.selection_handle();
        frame(&mut text, ctx);
        assert_eq!(
            strings(&text),
            ["No tasks to show right now.", "Add a task to get started."]
        );
        assert_eq!(text.get_size().0, 260.0);
        let (x, y, index) = text
            .with_prepared_layout(|view| {
                let second = view.runs().nth(1).unwrap();
                let glyph = &second.glyphs[0];
                (
                    glyph.x + glyph.w * 0.25,
                    second.line_top + second.line_height * 0.5,
                    glyph.start,
                )
            })
            .unwrap();
        assert_eq!(selection.collapse_at(x, y).unwrap().index, index);
        let caret = selection.caret_rect(22.75, 1.0).unwrap();
        assert_eq!(caret.1, 22.75);
        let rects = text
            .range_rects(TextSelection::new(
                Some(Cursor::new(0, index)),
                Some(Cursor::new(0, index + 3)),
            ))
            .unwrap();
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].1, caret.1);
        selection.select_all();
        selection.set_visible(true);
        assert_eq!(selection.selected_text().as_deref(), Some(SOURCE));
        assert_eq!(selection.selection_rects().len(), 2);
        let selected = selection.get();
        let source_shape = std::ptr::from_ref(text.get_buffer().lines[0].shape_opt().unwrap());
        let prepared = text
            .with_prepared_layout(|view| view.runs().next().unwrap().glyphs.as_ptr())
            .unwrap();
        let revision = text.with_prepared_layout(|view| view.revision()).unwrap();
        text.color(Color::BLACK)
            .translate(crate::lib::peniko::kurbo::Affine::translate((3., 5.)));
        frame(&mut text, ctx);
        assert_eq!(
            text.with_prepared_layout(|view| view.revision()),
            Some(revision)
        );
        assert_eq!(
            text.with_prepared_layout(|view| view.runs().next().unwrap().glyphs.as_ptr())
                .unwrap(),
            prepared
        );
        assert_eq!(
            std::ptr::from_ref(text.get_buffer().lines[0].shape_opt().unwrap()),
            source_shape
        );
        assert_eq!(selection.get(), selected);
        text.wrap_style(TextWrapStyle::Auto);
        assert!(text.with_prepared_layout(|_| ()).is_none());
        frame(&mut text, ctx);
        assert_ne!(
            text.with_prepared_layout(|view| view.revision()),
            Some(revision)
        );
        assert_eq!(
            strings(&text),
            ["No tasks to show right now. Add a task", "to get started."]
        );
        assert_eq!(
            std::ptr::from_ref(text.get_buffer().lines[0].shape_opt().unwrap()),
            source_shape
        );
        assert_eq!(text.get_buffer().lines[0].text(), SOURCE);
    });
}
#[test]
fn forced_paragraphs_balance_separately_without_source_newlines() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let source = format!("{SOURCE}\r\nYour files will appear here when you upload a document.");
        text.text(source.clone());
        frame(&mut text, ctx);
        assert_eq!(
            strings(&text),
            [
                "No tasks to show right now.",
                "Add a task to get started.",
                "Your files will appear here",
                "when you upload a document."
            ]
        );
        assert_eq!(text.get_buffer().lines.len(), 2);
        assert_eq!(
            text.get_buffer().lines[0].ending(),
            cosmic_text::LineEnding::CrLf
        );
    });
}
#[test]
fn full_host_alignment_remains_independent_of_selected_break_width() {
    for (align, direction) in [
        (TextAlign::Left, None),
        (TextAlign::Right, None),
        (TextAlign::Center, None),
        (TextAlign::Start, Some(TextAlignDirection::Rtl)),
        (TextAlign::End, Some(TextAlignDirection::Rtl)),
        (TextAlign::Justified, None),
    ] {
        with_build_context(|ctx| {
            let mut text = setup(ctx);
            text.align(align).align_direction(direction);
            frame(&mut text, ctx);
            let rows: Vec<_> = text
                .with_prepared_layout(|view| {
                    view.runs()
                        .map(|run| {
                            let left = run.glyphs.iter().map(|g| g.x).reduce(f32::min).unwrap();
                            let right = run
                                .glyphs
                                .iter()
                                .map(|g| g.x + g.w)
                                .reduce(f32::max)
                                .unwrap();
                            (left, right)
                        })
                        .collect()
                })
                .unwrap();
            assert_eq!(rows.len(), 2);
            for (index, (left, right)) in rows.iter().enumerate() {
                let error = match align {
                    TextAlign::Center => ((left + right) * 0.5 - 130.0).abs(),
                    TextAlign::Right | TextAlign::Start => (right - 260.0).abs(),
                    TextAlign::Justified if index == 0 => (right - 260.0).abs(),
                    _ => left.abs(),
                };
                assert!(error < 0.01, "{align:?} row {index}: {left}..{right}");
            }
        });
    }
}
#[test]
fn wrap_style_inherits_with_sparse_authored_precedence() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        text.text(SOURCE.to_owned());
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        let style = State::new(TextStyle {
            wrap_style: Some(TextWrapStyle::Balance),
            ..Default::default()
        });
        ctx.provide_text_style(owner.id(), &style).unwrap();
        text.resolve_inherited_style(ctx).unwrap();
        assert_eq!(text.props.attr.wrap_style, TextWrapStyle::Balance);
        text.wrap_style(TextWrapStyle::Auto);
        style.update(|s| s.font_size = Some(18.0));
        text.resolve_inherited_style(ctx).unwrap();
        assert_eq!(text.props.attr.wrap_style, TextWrapStyle::Auto);
        text.inherit_text_style()
            .resolve_inherited_style(ctx)
            .unwrap();
        assert_eq!(text.props.attr.wrap_style, TextWrapStyle::Balance);
    });
}
#[test]
fn clamped_balance_preserves_visible_glyphs_and_borrows_the_unchanged_source_tail() {
    for source in [
        "No tasks to show right now. Add a task to get started. This hidden ending must remain hidden.",
        "אבגדהוז abc טיכלמנסעפצ words אבגדהוז טיכלמנסעפצ words extra hidden tail",
    ] {
        with_build_context(|ctx| {
            let mut text = setup(ctx);
            let source = format!("{source} {source} {source}");
            text.text(source.clone())
                .wrap_style(TextWrapStyle::Auto)
                .ellipsize(TextEllipsize::LineClamp(NonZeroUsize::new(2).unwrap()));
            frame(&mut text, ctx);
            let clusters = |text: &Text| {
                let mut values: Vec<_> = text
                    .with_prepared_layout(|view| {
                        view.runs()
                            .enumerate()
                            .flat_map(|(row, run)| {
                                run.glyphs
                                    .iter()
                                    .filter(|g| {
                                        text.flow.borrow().includes(row, g)
                                            && run.text.get(g.start..g.end).is_some_and(|s| {
                                                s.chars().any(|c| !c.is_whitespace())
                                            })
                                    })
                                    .map(|g| (g.start, g.end, g.glyph_id))
                                    .collect::<Vec<_>>()
                            })
                            .collect()
                    })
                    .unwrap();
                values.sort();
                values
            };
            let original = clusters(&text);
            assert!(
                text.get_buffer().layout_runs().count() > 2,
                "clamp case must overflow: {source}"
            );
            let raw_rows = text.get_buffer().layout_runs().count();
            let marker = text
                .line_clamp_marker()
                .expect("overflow must expose a clamp marker");
            text.wrap_style(TextWrapStyle::Balance);
            frame(&mut text, ctx);
            assert_eq!(clusters(&text), original);
            let after = text.line_clamp_marker().unwrap();
            assert_eq!(after.cursor, marker.cursor);
            assert!(after.bounds.0 >= -0.01 && after.bounds.0 + after.bounds.2 <= 260.01);
            assert_eq!(
                text.with_prepared_layout(|view| view.runs().count())
                    .unwrap(),
                raw_rows
            );
            let source_buffer = text.get_buffer();
            let source_tail = &source_buffer.lines[0].layout_opt().unwrap()[2].glyphs;
            assert!(
                text.with_prepared_layout(|view| std::ptr::eq(
                    view.runs().nth(2).unwrap().glyphs,
                    source_tail.as_slice()
                ))
                .unwrap()
            );
            assert_eq!(source_buffer.lines[0].text(), source.as_str());
        });
    }
}

#[test]
fn paragraph_ellipsis_keeps_balancing_and_its_original_cutoff() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.ellipsize(TextEllipsize::End(NonZeroUsize::new(3).unwrap()));
        frame(&mut text, ctx);
        assert_eq!(
            strings(&text),
            ["No tasks to show right now.", "Add a task to get started."]
        );
        let source = SOURCE.repeat(4);
        text.text(source.clone())
            .wrap_style(TextWrapStyle::Auto)
            .ellipsize(TextEllipsize::End(NonZeroUsize::new(2).unwrap()));
        frame(&mut text, ctx);
        let snapshot = |text: &Text| {
            let mut glyphs: Vec<_> = text
                .with_prepared_layout(|view| {
                    view.runs()
                        .flat_map(|run| {
                            run.glyphs
                                .iter()
                                .filter(|g| {
                                    g.start == g.end
                                        || run
                                            .text
                                            .get(g.start..g.end)
                                            .is_some_and(|s| s.chars().any(|c| !c.is_whitespace()))
                                })
                                .map(|g| (g.start, g.end, g.font_id, g.glyph_id, g.metadata))
                                .collect::<Vec<_>>()
                        })
                        .collect()
                })
                .unwrap();
            glyphs.sort_by_key(|g| (g.0, g.1, g.3, g.4));
            glyphs
        };
        let original = snapshot(&text);
        assert!(
            original.iter().any(|g| g.0 == g.1),
            "case must contain a native virtual ellipsis"
        );
        text.wrap_style(TextWrapStyle::Balance);
        frame(&mut text, ctx);
        assert_eq!(snapshot(&text), original);
        assert_eq!(
            text.with_prepared_layout(|view| view.runs().count())
                .unwrap(),
            2
        );
        assert_eq!(text.get_buffer().lines[0].text(), source);
    });
}

#[test]
fn editing_moves_on_prepared_visual_rows_instead_of_greedy_source_rows() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let selection = text.selection_handle();
        let editing = text.editing_handle();
        frame(&mut text, ctx);
        let second = SOURCE.find("Add").unwrap();
        selection.set(TextSelection::collapsed(Cursor::new(0, second)));
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Up, false);
        assert_eq!(selection.get().active().unwrap().index, 0);
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Down, false);
        assert_eq!(selection.get().active().unwrap().index, second);
        selection.set(TextSelection::collapsed(Cursor::new(0, second + 5)));
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Home, true);
        assert_eq!(selection.get().active().unwrap().index, second);
        assert_eq!(selection.get().anchor().unwrap().index, second + 5);
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::End, false);
        assert_eq!(selection.get().active().unwrap().index, SOURCE.len());
        assert_eq!(text.get_buffer().lines[0].text(), SOURCE);
    });
}

#[test]
fn projected_keyboard_motion_can_leave_the_visible_viewport() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.text(format!("{SOURCE}\n{SOURCE}")).height(px(23.0));
        let selection = text.selection_handle();
        let editing = text.editing_handle();
        frame(&mut text, ctx);
        selection.set(TextSelection::collapsed(Cursor::new_with_affinity(
            0,
            SOURCE.find("Add").unwrap(),
            cosmic_text::Affinity::After,
        )));
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Down, false);
        let cursor = selection.get().active().unwrap();
        assert_eq!(
            (cursor.line, cursor.index),
            (1, 0),
            "visual Down must reach the next logical paragraph outside the viewport"
        );
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Down, false);
        assert_eq!(
            selection.get().active().unwrap().index,
            SOURCE.find("Add").unwrap()
        );
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Home, false);
        assert_eq!(
            selection.get().active().unwrap().index,
            SOURCE.find("Add").unwrap()
        );
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Up, false);
        assert_eq!(selection.get().active().unwrap().index, 0);
    });
}

#[test]
fn no_wrap_bidi_navigation_uses_the_repaired_offscreen_row() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.text("AAPL\nAAPL\nAAPL".to_owned())
            .height(px(23.0))
            .line_height(24.0)
            .width(px(200.0))
            .direction(crate::text::TextDirection::Rtl)
            .align(TextAlign::Left)
            .wrap(TextWrap::None);
        let selection = text.selection_handle();
        let editing = text.editing_handle();
        for style in [TextWrapStyle::Auto, TextWrapStyle::Balance] {
            text.wrap_style(style);
            frame(&mut text, ctx);
            assert_eq!(
                text.with_prepared_layout(|view| view
                    .runs()
                    .map(|run| run.line_i)
                    .collect::<Vec<_>>()),
                Some(vec![0]),
            );
            selection.set(TextSelection::collapsed(Cursor::new(0, 0)));

            // Every source row has the same visual column. Reaching a row before it is painted
            // must use the same corrected glyph coordinates as the visible row.
            for (motion, line) in [
                (cosmic_text::Motion::Down, 1),
                (cosmic_text::Motion::Down, 2),
                (cosmic_text::Motion::Up, 1),
            ] {
                editing.move_cursor(ctx.font_system, motion, false);
                let cursor = selection.get().active().unwrap();
                assert_eq!((cursor.line, cursor.index), (line, 0), "{style:?}");
            }
        }
    });
}

#[test]
fn source_edits_retire_projected_rows_before_the_next_frame() {
    for route in 0..4 {
        with_build_context(|ctx| {
            let mut text = setup(ctx);
            let selection = text.selection_handle();
            let editing = text.editing_handle();
            frame(&mut text, ctx);
            selection.select_all();
            match route {
                0 => assert!(editing.insert("tiny")),
                1 => {
                    let attrs = text.props.attr.cosmic_attrs();
                    text.get_buffer_mut().set_text(
                        "tiny",
                        &attrs,
                        cosmic_text::Shaping::Advanced,
                        None,
                    );
                    text.mark_edited();
                }
                2 => {
                    text.text("tiny".to_owned());
                    let _ = text.editing_handle();
                }
                _ => text.set_buffer("tiny"),
            }
            editing.move_cursor(ctx.font_system, cosmic_text::Motion::Up, false);
            for _ in 0..3 {
                editing.move_cursor(ctx.font_system, cosmic_text::Motion::End, false);
                assert_eq!(
                    selection.get().active().unwrap().index,
                    4,
                    "stale projected row after edit, route={route}"
                );
            }
        });
    }
}

#[test]
fn source_edits_cannot_hit_the_previous_clamp_marker() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.text(SOURCE.repeat(3))
            .ellipsize(TextEllipsize::LineClamp(NonZeroUsize::new(2).unwrap()));
        let selection = text.selection_handle();
        let editing = text.editing_handle();
        frame(&mut text, ctx);
        let marker = text.line_clamp_marker().unwrap();
        assert!(marker.cursor.index > 4);
        assert!(editing.replace("tiny"));
        let (x, y, w, h) = marker.bounds;
        let hit = selection.collapse_at(x + w * 0.5, y + h * 0.5);
        assert!(
            hit.is_none_or(|c| c.line == 0 && c.index <= 4),
            "old marker returned an invalid source cursor: {hit:?}"
        );
    });
}

#[test]
fn projected_motion_keeps_masked_source_graphemes_and_page_navigation() {
    use unicode_segmentation::UnicodeSegmentation;
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.obscured(true)
            .width(px(60.0))
            .wrap_style(TextWrapStyle::Auto);
        text.wrap(crate::text::TextWrap::Glyph);
        text.text("x".repeat(80));
        let selection = text.selection_handle();
        let editing = text.editing_handle();
        frame(&mut text, ctx);
        let capacity = text
            .with_prepared_layout(|view| view.runs().next().unwrap().glyphs.len())
            .unwrap();
        assert!(capacity >= 3);
        let source = format!("e\u{301}😀{}", "x".repeat(capacity * 2 - 1));
        text.text(source.clone()).wrap_style(TextWrapStyle::Balance);
        frame(&mut text, ctx);
        assert!(
            text.flow.borrow().has_projection(),
            "constructed orphan must require reflow"
        );
        let masked_index = text
            .with_prepared_layout(|view| view.runs().nth(1).unwrap().glyphs[0].start)
            .unwrap();
        let grapheme = masked_index / super::super::obscuring::BULLET.len_utf8();
        let expected = source.grapheme_indices(true).nth(grapheme).unwrap().0;
        // Glyph wraps share a byte boundary: the next visual row uses its After side.
        selection.set(TextSelection::collapsed(Cursor::new_with_affinity(
            0,
            expected,
            cosmic_text::Affinity::After,
        )));
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Up, false);
        assert_eq!(selection.get().active().unwrap().index, 0);
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Down, false);
        assert_eq!(selection.get().active().unwrap().index, expected);
        assert!(selection.selected_text().is_none());
        assert_eq!(text.get_buffer().lines[0].text(), source);
    });
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let selection = text.selection_handle();
        let editing = text.editing_handle();
        frame(&mut text, ctx);
        selection.set(TextSelection::collapsed(Cursor::new(0, 0)));
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::PageDown, false);
        assert_eq!(
            selection.get().active().unwrap().index,
            SOURCE.find("Add").unwrap()
        );
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::PageUp, false);
        assert_eq!(selection.get().active().unwrap().index, 0);
        editing.move_cursor(ctx.font_system, cosmic_text::Motion::Vertical(23), false);
        assert_eq!(
            selection.get().active().unwrap().index,
            SOURCE.find("Add").unwrap()
        );
        editing.move_cursor(
            ctx.font_system,
            cosmic_text::Motion::LayoutCursor(cosmic_text::LayoutCursor {
                line: 0,
                layout: 0,
                glyph: 0,
            }),
            false,
        );
        assert_eq!(selection.get().active().unwrap().index, 0);
    });
}

#[test]
fn viewport_growth_prepares_new_balanced_paragraphs() {
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.text(
            std::iter::repeat_n(SOURCE, 100)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .height(px(23.0));
        frame(&mut text, ctx);
        assert!(
            text.with_prepared_layout(|view| view.runs().all(|r| r.line_i == 0))
                .unwrap()
        );
        let shape = std::ptr::from_ref(text.get_buffer().lines[0].shape_opt().unwrap());
        text.height(px(140.0));
        frame(&mut text, ctx);
        assert_eq!(
            text.with_prepared_layout(|view| view.runs().map(|r| r.line_i).max())
                .unwrap(),
            Some(3)
        );
        assert_eq!(
            std::ptr::from_ref(text.get_buffer().lines[0].shape_opt().unwrap()),
            shape
        );
    });
}

#[test]
fn bounded_projection_does_not_shape_clamped_or_distant_hidden_paragraphs() {
    for clamped in [false, true] {
        with_build_context(|ctx| {
            let mut text = setup(ctx);
            if clamped {
                text.ellipsize(TextEllipsize::LineClamp(NonZeroUsize::new(2).unwrap()));
            }
            let mut source = Buffer::new(ctx.font_system, Metrics::new(14.0, 22.75));
            source.set_text(
                &std::iter::repeat_n(SOURCE, 100)
                    .collect::<Vec<_>>()
                    .join("\n"),
                &text.props.attr.cosmic_attrs(),
                cosmic_text::Shaping::Advanced,
                None,
            );
            source.set_wrap(cosmic_text::Wrap::Word);
            source.set_size(Some(260.0), Some(140.0));
            source.shape_until_scroll(ctx.font_system, false);
            assert!(source.lines[99].shape_opt().is_none());
            let mut prepared = Prepared::default();
            prepared.configure(
                &text.props.attr,
                ctx.font_system,
                text.props.content.composes_inline_leading(),
            );
            prepared.prepare(ctx.font_system, &mut source);
            assert!(
                source.lines[99].shape_opt().is_none(),
                "projection shaped the hidden tail, clamp={clamped}"
            );
            assert!(prepared.runs(&source).count() >= 2);
            if clamped {
                assert!(
                    prepared.paragraphs.len() <= 2,
                    "clamping allocated per hidden paragraph"
                );
            }
        });
    }
}

#[test]
fn paragraph_ellipsis_uses_the_first_rich_span_instead_of_owner_defaults() {
    use crate::text::{RichText, TextSpan, TextSpanStyle, TextWeight};
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let source = SOURCE.repeat(5);
        text.rich_text(
            RichText::new([
                TextSpan {
                    metadata: 71,
                    text: source[..2].into(),
                    style: TextSpanStyle {
                        font_size: Some(20.0),
                        weight: Some(TextWeight::BOLD),
                        color: Some(Color::rgb(30, 70, 150)),
                        ..Default::default()
                    },
                },
                TextSpan {
                    metadata: 82,
                    text: source[2..].into(),
                    ..Default::default()
                },
            ])
            .unwrap(),
        )
        .wrap_style(TextWrapStyle::Auto)
        .ellipsize(TextEllipsize::End(NonZeroUsize::new(2).unwrap()));
        frame(&mut text, ctx);
        let markers = |text: &Text| {
            text.with_prepared_layout(|view| {
                view.runs()
                    .flat_map(|r| {
                        r.glyphs
                            .iter()
                            .filter(|g| g.start == g.end)
                            .map(|g| (g.font_id, g.glyph_id, g.metadata, g.font_size, g.color_opt))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap()
        };
        let original = markers(&text);
        assert!(!original.is_empty());
        assert!(
            original
                .iter()
                .all(|g| g.2 == 71 && g.3 == 20.0 && g.4.is_some())
        );
        text.wrap_style(TextWrapStyle::Balance);
        frame(&mut text, ctx);
        assert_eq!(markers(&text), original);
    });
}

#[test]
fn mixed_span_reflow_keeps_following_paragraphs_visible_and_measures_real_height() {
    use crate::text::{RichText, TextSpan, TextSpanStyle};
    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let rich = RichText::new([
            TextSpan {
                metadata: 11,
                text: "small small small ".into(),
                style: TextSpanStyle {
                    line_height: Some(20.0.into()),
                    ..Default::default()
                },
            },
            TextSpan {
                metadata: 22,
                text: "BIG BIG".into(),
                style: TextSpanStyle {
                    font_size: Some(40.0),
                    line_height: Some(60.0.into()),
                    ..Default::default()
                },
            },
            TextSpan {
                metadata: 33,
                text: "\nVisible tail".into(),
                style: TextSpanStyle {
                    line_height: Some(20.0.into()),
                    ..Default::default()
                },
            },
        ])
        .unwrap();
        text.rich_text(rich)
            .width(px(210.0))
            .height(px(110.0))
            .wrap_style(TextWrapStyle::Auto);
        frame(&mut text, ctx);
        text.wrap_style(TextWrapStyle::Balance);
        frame(&mut text, ctx);
        let rows: Vec<_> = text
            .with_prepared_layout(|view| {
                view.runs()
                    .map(|r| (r.line_i, r.line_top, r.line_height))
                    .collect()
            })
            .unwrap();
        assert_eq!(rows.iter().filter(|r| r.0 == 0).count(), 2);
        assert!(
            rows.iter().any(|r| r.0 == 1),
            "tail must remain visible after first paragraph shrinks: {rows:?}"
        );
        assert!(rows.iter().find(|r| r.0 == 1).unwrap().1 < 110.0);
        text.height(taffy::Dimension::auto());
        frame(&mut text, ctx);
        let total = text
            .with_prepared_layout(|view| {
                view.runs()
                    .map(|r| r.line_top + r.line_height)
                    .reduce(f32::max)
                    .unwrap()
            })
            .unwrap();
        assert!((text.get_size().1 - total).abs() < 0.01);
    });
}

#[test]
fn mixed_direction_no_wrap_preserves_intrinsic_width_and_centers_the_full_line() {
    use crate::text::{TextWrap, TextWrapStyle};
    use cosmic_text::Direction;

    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.text("Buy بيع 12.5".to_owned())
            .width(taffy::style::Dimension::auto())
            .wrap_style(TextWrapStyle::Auto)
            .align(TextAlign::Center);
        text.wrap(TextWrap::None);
        text.get_buffer_mut().set_direction(Direction::RightToLeft);
        frame(&mut text, ctx);

        let (width, _) = text.get_size();
        let (measured, _) = text.measure_text_size("Buy بيع 12.5", ctx.font_system);
        assert!((width - measured).abs() < 0.01);
        text.with_prepared_layout(|view| {
            let mut runs = view.runs();
            let run = runs.next().unwrap();
            assert!(run.rtl);
            assert!(runs.next().is_none());
            let advance = run.glyphs.iter().map(|glyph| glyph.w).sum::<f32>();
            assert!((width - advance).abs() < 0.01, "{width} vs {advance}");
            for glyph in run.glyphs {
                assert!(glyph.x >= -0.01 && glyph.x + glyph.w <= width + 0.01);
            }
        })
        .unwrap();

        for host in [width + 40.0, 32.0] {
            text.width(px(host));
            frame(&mut text, ctx);
            text.with_prepared_layout(|view| {
                let mut runs = view.runs();
                let row = runs.next().unwrap();
                assert!(runs.next().is_none(), "the constrained host must not wrap");
                assert!((row.line_w - width).abs() < 0.01);
                let right = row
                    .glyphs
                    .iter()
                    .map(|glyph| glyph.x + glyph.w)
                    .fold(f32::NEG_INFINITY, f32::max);
                assert!((right - (host - (host - width).max(0.0) * 0.5)).abs() < 0.01);
            })
            .unwrap();
        }
    });
}

#[test]
fn paragraph_end_ellipsis_keeps_words_opposite_to_the_base_direction() {
    use crate::text::{TextDirection, TextWrap};

    with_build_context(|ctx| {
        let mut text = setup(ctx);
        text.width(px(80.))
            .wrap_style(TextWrapStyle::Auto)
            .direction(TextDirection::Rtl)
            .align(TextAlign::Left)
            .ellipsize(TextEllipsize::End(NonZeroUsize::MIN));

        for wrap in [TextWrap::None, TextWrap::Word] {
            text.wrap(wrap);
            for (source, truncated) in [("AAPL", false), ("AAPL USD CASH", true)] {
                text.text(source.to_owned());
                frame(&mut text, ctx);

                text.with_prepared_layout(|view| {
                    let mut runs = view.runs();
                    let row = runs.next().unwrap();
                    assert_eq!(row.text, source);
                    assert!(row.rtl);
                    assert!(runs.next().is_none());

                    let glyphs = row.glyphs;
                    assert!(glyphs.iter().any(|glyph| glyph.start < glyph.end));
                    assert_eq!(
                        glyphs.iter().any(|glyph| glyph.start == glyph.end),
                        truncated
                    );
                    if !truncated {
                        assert_eq!(glyphs.len(), source.len());
                    }
                    let left = glyphs.iter().map(|glyph| glyph.x).reduce(f32::min).unwrap();
                    let right = glyphs
                        .iter()
                        .map(|glyph| glyph.x + glyph.w)
                        .reduce(f32::max)
                        .unwrap();
                    assert!(left.abs() < 0.01, "{wrap:?} {source} was shifted to {left}");
                    assert!(right <= 80.01 && (right - row.line_w).abs() < 0.01);
                })
                .unwrap();
            }
        }
    });
}

#[test]
fn inline_end_ellipsis_preserves_the_whole_prepared_source_line() {
    use crate::text::{TextDirection, TextWrap};

    with_build_context(|ctx| {
        let mut text = setup(ctx);
        let source = "AAPL USD CASH";
        text.text(source.to_owned())
            .width(px(80.))
            .wrap_style(TextWrapStyle::Auto)
            .direction(TextDirection::Rtl)
            .align(TextAlign::Left);
        text.wrap(TextWrap::None);
        let source_glyphs = |text: &Text| {
            text.with_prepared_layout(|view| {
                let mut runs = view.runs();
                let row = runs.next().unwrap();
                assert_eq!(row.text, source);
                assert!(runs.next().is_none());
                row.glyphs
                    .iter()
                    .map(|g| (g.start, g.end, g.x, g.w))
                    .collect::<Vec<_>>()
            })
            .unwrap()
        };
        frame(&mut text, ctx);
        let expected = source_glyphs(&text);
        let whole_source =
            || TextSelection::new(Some(Cursor::new(0, 0)), Some(Cursor::new(0, source.len())));
        let range = text.range_rects(whole_source()).unwrap();
        text.ellipsize(TextEllipsize::InlineEnd);
        frame(&mut text, ctx);
        assert_eq!(source_glyphs(&text), expected);
        assert_eq!(text.range_rects(whole_source()).unwrap(), range);
    });
}
