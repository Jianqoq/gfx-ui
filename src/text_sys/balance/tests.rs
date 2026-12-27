use super::*;
use cosmic_text::{Attrs, Family, FontSystem, Metrics, Shaping};

fn fonts() -> FontSystem {
    let mut fonts = FontSystem::new();
    fonts
        .db_mut()
        .load_font_data(include_bytes!("../../../tests/fonts/Inter.ttf").to_vec());
    fonts
}
fn buffer(fonts: &mut FontSystem, text: &str, wrap: Wrap, width: f32) -> Buffer {
    let mut buffer = Buffer::new(fonts, Metrics::new(14.0, 22.75));
    buffer.set_wrap(wrap);
    buffer.set_size(Some(width), None);
    buffer.set_text(
        text,
        &Attrs::new().family(Family::Name("Inter")),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(fonts, false);
    buffer
}
fn balance(buffer: &Buffer, paragraph: usize, width: f32) -> Option<Vec<LayoutLine>> {
    let line = &buffer.lines[paragraph];
    balanced_lines(
        line.shape_opt()?,
        line.text(),
        line.align(),
        WrapOptions::from_buffer(buffer),
        width,
        line.layout_opt()?,
    )
}
fn strings(source: &str, lines: &[LayoutLine]) -> Vec<String> {
    lines
        .iter()
        .map(|line| {
            let start = line.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
            let end = line.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
            source[start..end].trim().to_owned()
        })
        .collect()
}
#[test]
fn browser_inter_balance_breaks_preserve_two_lines_and_source() {
    // Chrome 156, loaded Inter 14/400, 260px, not a greedy second-line orphan.
    let samples = [
        (
            "No tasks to show right now. Add a task to get started.",
            ["No tasks to show right now.", "Add a task to get started."],
        ),
        (
            "Your files will appear here when you upload a document.",
            ["Your files will appear here", "when you upload a document."],
        ),
        (
            "This balanced heading should wrap into two similar lines.",
            [
                "This balanced heading should",
                "wrap into two similar lines.",
            ],
        ),
    ];
    let mut fonts = fonts();
    for (source, expected) in samples {
        let buffer = buffer(&mut fonts, source, Wrap::Word, 260.0);
        let original = buffer.lines[0].layout_opt().unwrap();
        let lines = balance(&buffer, 0, 260.0).expect("greedy orphan must be balanced");
        assert_eq!(strings(source, &lines), expected);
        assert_eq!(lines.len(), original.len());
        assert!(variance(&lines).unwrap() < variance(original).unwrap());
        assert_eq!(buffer.size().0, Some(260.0));
        assert_eq!(buffer.lines[0].text(), source);
    }
}
#[test]
fn balance_is_per_forced_paragraph_and_does_not_reshape_source() {
    let source = "No tasks to show right now. Add a task to get started.\r\nShort.";
    let mut fonts = fonts();
    let buffer = buffer(&mut fonts, source, Wrap::Word, 260.0);
    let shape = std::ptr::from_ref(buffer.lines[0].shape_opt().unwrap());
    assert!(balance(&buffer, 0, 260.0).is_some());
    assert!(balance(&buffer, 1, 260.0).is_none());
    assert_eq!(
        std::ptr::from_ref(buffer.lines[0].shape_opt().unwrap()),
        shape
    );
    assert_eq!(buffer.lines[0].ending(), cosmic_text::LineEnding::CrLf);
    assert_eq!(buffer.lines[1].text(), "Short.");
}
#[test]
fn no_wrap_single_lines_and_unbounded_or_invalid_widths_need_no_balance() {
    let mut fonts = fonts();
    for wrap in [Wrap::None, Wrap::Word, Wrap::WordOrGlyph, Wrap::Glyph] {
        let buffer = buffer(&mut fonts, "Short", wrap, 260.0);
        for width in [260.0, 0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(balance(&buffer, 0, width).is_none());
        }
    }
}
#[test]
fn narrow_unicode_and_long_paragraphs_keep_original_break_opportunities() {
    let mut fonts = fonts();
    for source in [
        "supercalifragilisticexpialidocious",
        "你好世界你好世界你好",
        "a\u{301}b\u{301}c\u{301}d\u{301}e\u{301}",
    ] {
        for wrap in [Wrap::Word, Wrap::WordOrGlyph, Wrap::Glyph] {
            for width in [0.25, 16.0, 80.0] {
                let buffer = buffer(&mut fonts, source, wrap, width);
                let count = buffer.lines[0].layout_opt().unwrap().len();
                if let Some(lines) = balance(&buffer, 0, width) {
                    assert_eq!(lines.len(), count);
                    assert!(lines.iter().flat_map(|l| &l.glyphs).all(|g| {
                        source.is_char_boundary(g.start) && source.is_char_boundary(g.end)
                    }));
                }
            }
        }
    }
    let source = "word ".repeat(100);
    let buffer = buffer(&mut fonts, &source, Wrap::Word, 35.0);
    assert!(buffer.lines[0].layout_opt().unwrap().len() > 10);
    assert!(balance(&buffer, 0, 35.0).is_none());
}
