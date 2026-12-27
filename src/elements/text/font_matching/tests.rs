//! Requested weight must not make a loaded named family disappear during shaping.
use super::super::*;
use crate::{
    testing::with_build_context,
    text::{Family, RichText, TextSpan, TextSpanStyle, TextStyle, TextWeight},
    var::State,
};

// The test-only variable font declares "Inter" in its name table. Asking for
// a different family silently exercises platform fallback instead of its weight axis.
const INTER_FAMILY: &str = "Inter";
const INTER: &[u8] = include_bytes!("../../../../tests/fonts/Inter.ttf");
fn prepare(text: &mut Text, ctx: &mut BuildContext) -> Vec<(usize, Vec<String>)> {
    text.before_compute_layout(ctx, true).unwrap();
    let display = text.display_buffer();
    display
        .borrow_mut()
        .shape_until_scroll(ctx.font_system, false);
    let buffer = display.borrow();
    buffer
        .layout_runs()
        .flat_map(|run| {
            run.glyphs.iter().map(|g| {
                (
                    g.start,
                    ctx.font_system
                        .db()
                        .face(g.font_id)
                        .unwrap()
                        .families
                        .iter()
                        .map(|(name, _)| name.clone())
                        .collect(),
                )
            })
        })
        .collect()
}
fn declaration(family: Family, weight: u16) -> TextStyle {
    TextStyle {
        family: Some(family),
        weight: Some(TextWeight(weight)),
        font_size: Some(22.),
        line_height: Some(26.0.into()),
        ..Default::default()
    }
}
fn inter(ctx: &mut BuildContext) {
    ctx.font_system.db_mut().load_font_data(INTER.to_vec());
    assert!(
        ctx.font_system
            .db()
            .query(&cosmic_text::fontdb::Query {
                families: &[cosmic_text::Family::Name(INTER_FAMILY)],
                ..Default::default()
            })
            .is_some()
    );
}
#[test]
fn variable_family_retains_in_range_weight_and_clamps_out_of_range_without_fallback() {
    with_build_context(|ctx| {
        inter(ctx);
        let mut text = Text::build(ctx).unwrap();
        text.text("Variable".to_owned());
        let source = State::new(declaration(Family::Name(INTER_FAMILY), 550));
        ctx.provide_text_style(text.id(), &source).unwrap();
        for weight in [550, 600, 1000] {
            source.update(|s| s.weight = Some(TextWeight(weight)));
            assert!(
                prepare(&mut text, ctx)
                    .iter()
                    .all(|(_, names)| names.iter().any(|n| n == INTER_FAMILY)),
                "variable family was discarded at {weight}"
            );
            assert_eq!(
                text.props.attr.weight.get(),
                TextWeight(weight),
                "font matching changed the authored declaration"
            );
        }
    });
}
#[cfg(target_os = "windows")]
mod windows {
    use super::*;
    fn fonts(ctx: &mut BuildContext) {
        let directory = std::path::PathBuf::from(
            std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()),
        )
        .join("Fonts");
        for file in ["consola.ttf", "consolab.ttf", "georgia.ttf", "georgiab.ttf"] {
            ctx.font_system
                .db_mut()
                .load_font_file(directory.join(file))
                .unwrap();
        }
    }
    #[test]
    fn absent_static_weight_uses_the_requested_family_in_property_and_buffer_text() {
        with_build_context(|ctx| {
            fonts(ctx);
            let mut text = Text::build(ctx).unwrap();
            text.text("Named".to_owned());
            let source = State::new(declaration(Family::Name("Consolas"), 400));
            ctx.provide_text_style(text.id(), &source).unwrap();
            for family in ["Consolas", "Georgia"] {
                for weight in [100, 400, 500, 600, 700, 900] {
                    source.set(declaration(Family::Name(family), weight));
                    let glyphs = prepare(&mut text, ctx);
                    assert!(!glyphs.is_empty());
                    assert!(
                        glyphs
                            .iter()
                            .all(|(_, names)| names.iter().any(|n| n == family)),
                        "{family}/{weight} fell back to {glyphs:?}"
                    );
                    assert_eq!(text.props.attr.weight.get(), TextWeight(weight));
                    let width = text.get_buffer().layout_runs().next().unwrap().line_w;
                    let measured = text.measure_text_size("Named", ctx.font_system).0;
                    assert!(
                        (measured - width).abs() < 0.01,
                        "measurement did not use the displayed family"
                    );
                    text.set_buffer("Buffer");
                    text.mark_edited();
                    assert!(
                        prepare(&mut text, ctx)
                            .iter()
                            .all(|(_, names)| names.iter().any(|n| n == family)),
                        "edited buffer lost {family}/{weight}"
                    );
                    text.text("Named".to_owned());
                }
            }
        });
    }
    #[test]
    fn rich_family_override_inherits_authored_weight_before_resolving_each_face() {
        with_build_context(|ctx| {
            fonts(ctx);
            inter(ctx);
            let mut text = Text::build(ctx).unwrap();
            ctx.provide_text_style(text.id(), declaration(Family::Name("Consolas"), 600))
                .unwrap();
            text.rich_text(
                RichText::new([
                    TextSpan::new("X"),
                    TextSpan {
                        text: "Y".into(),
                        style: TextSpanStyle {
                            family: Some(Family::Name(INTER_FAMILY)),
                            ..Default::default()
                        },
                        metadata: 0,
                    },
                ])
                .unwrap(),
            );
            let glyphs = prepare(&mut text, ctx);
            assert!(
                glyphs
                    .iter()
                    .filter(|(i, _)| *i == 0)
                    .all(|(_, names)| names.iter().any(|n| n == "Consolas"))
            );
            assert!(
                glyphs
                    .iter()
                    .filter(|(i, _)| *i == 1)
                    .all(|(_, names)| names.iter().any(|n| n == INTER_FAMILY))
            );
            let buffer = text.get_buffer();
            assert_eq!(
                buffer.lines[0].attrs_list().get_span(1).weight.0,
                600,
                "span inherited the resolved static-face weight instead of the CSS declaration"
            );
        });
    }
    #[test]
    fn masked_display_uses_the_same_resolved_family_as_its_source() {
        with_build_context(|ctx| {
            fonts(ctx);
            let mut text = Text::build(ctx).unwrap();
            text.text("Secret".to_owned()).obscured(true);
            ctx.provide_text_style(text.id(), declaration(Family::Name("Consolas"), 600))
                .unwrap();
            let glyphs = prepare(&mut text, ctx);
            assert!(!glyphs.is_empty());
            assert!(
                glyphs
                    .iter()
                    .all(|(_, names)| names.iter().any(|n| n == "Consolas")),
                "mask changed the requested family"
            );
        });
    }
}

#[test]
fn unavailable_family_keeps_its_original_fallback_attributes() {
    with_build_context(|ctx| {
        let mut attrs = cosmic_text::Attrs::new()
            .family(cosmic_text::Family::Name("Unavailable test font family"))
            .weight(cosmic_text::Weight(600))
            .metadata(42)
            .letter_spacing(0.1);
        let original = attrs.clone();
        super::resolve_weight(&mut attrs, ctx.font_system);
        assert_eq!(attrs, original);
    });
}

#[test]
fn buffer_replacement_does_not_erase_following_manual_span_metadata() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("Prior".to_owned());
        prepare(&mut text, ctx);
        text.set_buffer("AB");
        {
            let mut buffer = text.buffer.borrow_mut();
            let defaults = buffer.lines[0].attrs_list().defaults();
            let mut attrs = cosmic_text::AttrsList::new(&defaults);
            attrs.add_span(0..1, &defaults.metadata(77));
            buffer.lines[0].set_attrs_list(attrs);
        }
        text.mark_edited();
        prepare(&mut text, ctx);
        assert_eq!(
            text.get_buffer().lines[0].attrs_list().get_span(0).metadata,
            77
        );
    });
}

#[test]
fn font_weight_query_reports_inherited_and_explicit_values_not_static_face_substitution() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("Declared weight".to_owned());
        let source = State::new(TextStyle {
            weight: Some(TextWeight::MEDIUM),
            ..Default::default()
        });
        ctx.provide_window_text_style(&source).unwrap();
        prepare(&mut text, ctx);
        assert_eq!(text.get_font_weight(), TextWeight::MEDIUM);
        text.weight(TextWeight::BOLD);
        source.update(|style| style.weight = Some(TextWeight::LIGHT));
        prepare(&mut text, ctx);
        assert_eq!(text.get_font_weight(), TextWeight::BOLD);
        text.inherit_text_style();
        prepare(&mut text, ctx);
        assert_eq!(text.get_font_weight(), TextWeight::LIGHT);
    });
}

#[test]
fn optical_family_follows_live_size_and_each_rich_run() {
    use crate::text::{OpticalFont, OpticalFontFamily};
    static FAMILY: OpticalFontFamily = OpticalFontFamily::new(
        INTER_FAMILY,
        32.,
        &[
            OpticalFont::new(16., "Optical test 16"),
            OpticalFont::new(18., "Missing optical test 18"),
            OpticalFont::new(32., "Optical test 32"),
        ],
        &[],
    );

    with_build_context(|ctx| {
        inter(ctx);
        let selected = ctx
            .font_system
            .db()
            .faces()
            .find(|face| face.families.iter().any(|(name, _)| name == INTER_FAMILY))
            .unwrap()
            .clone();
        for name in ["Optical test 16", "Optical test 32"] {
            let mut face = selected.clone();
            face.families = vec![(name.to_owned(), selected.families[0].1)];
            ctx.font_system.db_mut().push_face_info(face);
        }
        let mut text = Text::build(ctx).unwrap();
        text.family(Family::Optical(&FAMILY)).text("A".to_owned());
        for (size, expected) in [
            (16., "Optical test 16"),
            (16.5, INTER_FAMILY),
            (18., INTER_FAMILY),
            (40., "Optical test 32"),
            (16., "Optical test 16"),
        ] {
            text.font_size(size);
            let glyphs = prepare(&mut text, ctx);
            assert!(!glyphs.is_empty());
            assert!(
                glyphs
                    .iter()
                    .all(|(_, names)| names.iter().any(|name| name == expected))
            );
        }

        text.set_buffer("Edited");
        text.mark_edited();
        assert!(
            prepare(&mut text, ctx)
                .iter()
                .all(|(_, names)| names.iter().any(|name| name == "Optical test 16"))
        );
        text.rich_text(
            RichText::new([
                TextSpan::new("A"),
                TextSpan {
                    text: "B".to_owned(),
                    style: TextSpanStyle {
                        font_size: Some(32.),
                        ..Default::default()
                    },
                    metadata: 0,
                },
            ])
            .unwrap(),
        );
        let glyphs = prepare(&mut text, ctx);
        for (index, expected) in [(0, "Optical test 16"), (1, "Optical test 32")] {
            assert!(
                glyphs
                    .iter()
                    .any(|(start, names)| *start == index
                        && names.iter().any(|name| name == expected))
            );
        }
        assert_eq!(text.get_font_size(), 16.);
    });
}

#[cfg(target_os = "windows")]
mod preferred_fallback {
    use super::*;
    use crate::text::OpticalFontFamily;
    use cosmic_text::{Fallback, FontSystem};
    use unicode_script::Script;

    struct Policy;
    impl Fallback for Policy {
        fn script_fallback(&self, script: Script, _: &str) -> &[&'static str] {
            match script {
                Script::Arabic => &["Unavailable fallback test family", "Segoe UI"],
                _ => &[],
            }
        }

        fn common_fallback(&self) -> &[&'static str] {
            &[]
        }

        fn forbidden_fallback(&self) -> &[&'static str] {
            &[]
        }
    }

    static FAMILY: OpticalFontFamily =
        OpticalFontFamily::new(INTER_FAMILY, 32., &[], &[]).with_preferred_fallbacks(&Policy);

    fn setup(text: &mut Text, ctx: &mut BuildContext) {
        inter(ctx);
        let directory = std::path::PathBuf::from(
            std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()),
        )
        .join("Fonts");
        for name in ["segoeui.ttf", "seguisb.ttf", "DUBAI-MEDIUM.TTF"] {
            ctx.font_system
                .db_mut()
                .load_font_file(directory.join(name))
                .unwrap();
        }
        ctx.provide_text_style(text.id(), declaration(Family::Optical(&FAMILY), 500))
            .unwrap();
    }

    fn postscript_at(text: &Text, fonts: &FontSystem, index: usize) -> String {
        text.get_buffer()
            .layout_runs()
            .flat_map(|run| run.glyphs)
            .find(|glyph| glyph.start <= index && index < glyph.end)
            .and_then(|glyph| fonts.db().face(glyph.font_id))
            .unwrap()
            .post_script_name
            .clone()
    }

    #[test]
    fn keeps_primary_text_and_selects_the_nearest_face_in_preferred_family() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            setup(&mut text, ctx);
            let value = "X إعدادات Y";
            text.text(value.to_owned());
            let _ = prepare(&mut text, ctx);
            assert_eq!(postscript_at(&text, ctx.font_system, 2), "SegoeUI-Semibold");
            assert_ne!(postscript_at(&text, ctx.font_system, 1), "SegoeUI-Semibold");
            assert_eq!(text.get_font_weight(), TextWeight(500));
            let shown = text.get_buffer().layout_runs().next().unwrap().line_w;
            let measured = text.measure_text_size(value, ctx.font_system).0;
            assert!((shown - measured).abs() < 0.01, "{shown} vs {measured}");
        });
    }

    struct LocalizedPolicy;
    impl Fallback for LocalizedPolicy {
        fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
            match (script, locale.split('-').next()) {
                (Script::Arabic, Some("ar")) => &["Segoe UI"],
                (Script::Arabic, _) => &["Arial"],
                _ => &[],
            }
        }

        fn common_fallback(&self) -> &[&'static str] {
            &[]
        }

        fn forbidden_fallback(&self) -> &[&'static str] {
            &[]
        }
    }

    static LOCALIZED_FAMILY: OpticalFontFamily =
        OpticalFontFamily::new(INTER_FAMILY, 32., &[], &[])
            .with_preferred_fallbacks(&LocalizedPolicy);

    #[test]
    fn fallback_locale_inherits_changes_and_leaves_sibling_text_unchanged() {
        with_build_context(|ctx| {
            let outer = crate::elements::Rect::build(ctx).unwrap();
            let scope = crate::elements::Rect::build(ctx).unwrap();
            let mut text = Text::build(ctx).unwrap();
            let mut sibling = Text::build(ctx).unwrap();
            setup(&mut text, ctx);
            let arial = std::path::PathBuf::from(
                std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()),
            )
            .join("Fonts/arial.ttf");
            ctx.font_system.db_mut().load_font_file(arial).unwrap();
            ctx.tree.add_child(outer.id(), scope.id()).unwrap();
            ctx.tree.add_child(outer.id(), sibling.id()).unwrap();
            ctx.tree.add_child(scope.id(), text.id()).unwrap();
            let inherited = TextStyle {
                fallback_locale: Some("en-US".into()),
                ..declaration(Family::Optical(&LOCALIZED_FAMILY), 500)
            };
            ctx.provide_text_style(outer.id(), inherited).unwrap();
            ctx.provide_text_style(text.id(), TextStyle::default())
                .unwrap();
            let local = State::new(TextStyle::default());
            ctx.provide_text_style(scope.id(), &local).unwrap();
            let value = "X إعدادات Y";
            text.text(value.to_owned());
            sibling.text(value.to_owned());
            let _ = prepare(&mut text, ctx);
            let _ = prepare(&mut sibling, ctx);
            assert_eq!(postscript_at(&text, ctx.font_system, 2), "ArialMT");
            let identity = text.id();
            local.update(|style| style.fallback_locale = Some("ar-SA".into()));
            let _ = prepare(&mut text, ctx);
            let _ = prepare(&mut sibling, ctx);
            assert_eq!(postscript_at(&text, ctx.font_system, 2), "SegoeUI-Semibold");
            assert_eq!(postscript_at(&sibling, ctx.font_system, 2), "ArialMT");
            assert!(postscript_at(&text, ctx.font_system, 0).starts_with("Inter"));
            let shown = text.get_buffer().layout_runs().next().unwrap().line_w;
            let measured = text.measure_text_size(value, ctx.font_system).0;
            assert!((shown - measured).abs() < 0.01, "{shown} vs {measured}");
            local.set(TextStyle::default());
            let _ = prepare(&mut text, ctx);
            assert_eq!(postscript_at(&text, ctx.font_system, 2), "ArialMT");
            assert_eq!(text.id(), identity);
        });
    }

    #[test]
    fn inline_fallback_languages_follow_the_authored_ranges() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            setup(&mut text, ctx);
            let fonts = std::path::PathBuf::from(
                std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()),
            )
            .join("Fonts");
            ctx.font_system
                .db_mut()
                .load_font_file(fonts.join("arial.ttf"))
                .unwrap();
            let scope = State::new(TextStyle {
                fallback_locale: Some("en-US".into()),
                ..declaration(Family::Optical(&LOCALIZED_FAMILY), 500)
            });
            ctx.provide_text_style(text.id(), &scope).unwrap();
            let word = "إعدادات";
            let span = |locale: Option<&str>| TextSpan {
                text: word.to_owned(),
                style: TextSpanStyle {
                    fallback_locale: locale.map(Into::into),
                    ..Default::default()
                },
                metadata: 17,
            };
            let parts = [
                TextSpan::new("X "),
                span(Some("ar")),
                TextSpan::new(" / "),
                span(None),
            ];
            text.rich_text(RichText::new(parts).unwrap());
            let _ = prepare(&mut text, ctx);
            let later = 2 + word.len() + 3;
            assert_eq!(postscript_at(&text, ctx.font_system, 2), "SegoeUI-Semibold");
            assert_eq!(postscript_at(&text, ctx.font_system, later), "ArialMT");
            assert!(postscript_at(&text, ctx.font_system, 0).starts_with("Inter"));
            scope.update(|style| style.fallback_locale = Some("ar".into()));
            let _ = prepare(&mut text, ctx);
            assert_eq!(
                postscript_at(&text, ctx.font_system, later),
                "SegoeUI-Semibold"
            );
            scope.update(|style| style.fallback_locale = Some("en-US".into()));
            let _ = prepare(&mut text, ctx);
            let handle = text.editing_handle();
            let edit_at = cosmic_text::Cursor::new(0, 2 + 'إ'.len_utf8());
            handle.selection().set(TextSelection::collapsed(edit_at));
            assert!(handle.insert("\r\nت"));
            let _ = prepare(&mut text, ctx);
            let buffer = text.get_buffer();
            let face = |line, offset| {
                let glyph = buffer
                    .layout_runs()
                    .filter(|run| run.line_i == line)
                    .flat_map(|run| run.glyphs)
                    .find(|glyph| glyph.start <= offset && offset < glyph.end)
                    .unwrap();
                assert_eq!(glyph.metadata, 17);
                ctx.font_system
                    .db()
                    .face(glyph.font_id)
                    .unwrap()
                    .post_script_name
                    .as_str()
            };
            assert_eq!(face(1, 0), "SegoeUI-Semibold");
            assert_eq!(face(1, later - edit_at.index + 'ت'.len_utf8()), "ArialMT");
            assert_eq!(buffer.lines[0].ending().as_str(), "\r\n");
            drop(buffer);
            assert!(handle.replace(word));
            let _ = prepare(&mut text, ctx);
            assert_eq!(postscript_at(&text, ctx.font_system, 0), "ArialMT");
        });
    }

    #[test]
    fn editing_retires_the_generated_attributes_before_inheriting_span_style() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            setup(&mut text, ctx);
            let handle = text.editing_handle();
            let a = "\u{639}";
            let b = "\u{631}";
            let mut arabic = TextSpan::new(format!("{a}{b}"));
            arabic.metadata = 17;
            let explicit = TextSpan {
                text: a.to_owned(),
                style: TextSpanStyle {
                    family: Some(Family::Name("Dubai")),
                    ..Default::default()
                },
                metadata: 27,
            };
            text.rich_text(RichText::new([arabic, TextSpan::new("\r\n"), explicit]).unwrap());
            let _ = prepare(&mut text, ctx);
            assert_eq!(postscript_at(&text, ctx.font_system, 0), "SegoeUI-Semibold");
            assert_eq!(
                text.get_buffer().lines[1].attrs_list().get_span(0).family,
                cosmic_text::Family::Name("Dubai")
            );
            handle
                .selection()
                .set(TextSelection::collapsed(cosmic_text::Cursor::new(
                    0,
                    a.len(),
                )));
            assert!(handle.insert("X"));
            let _ = prepare(&mut text, ctx);
            assert_eq!(handle.text(), format!("{a}X{b}\r\n{a}"));
            let buffer = text.get_buffer();
            assert_eq!(buffer.lines[0].attrs_list().get_span(0).metadata, 17);
            assert_eq!(buffer.lines[1].attrs_list().get_span(0).metadata, 27);
            drop(buffer);
            assert!(postscript_at(&text, ctx.font_system, a.len()).starts_with("Inter"));
            let buffer = text.get_buffer_mut();
            let authored = buffer.lines[0].attrs_list().get_span(0);
            assert_eq!(authored.family, cosmic_text::Family::Name(INTER_FAMILY));
            assert_eq!(authored.weight.0, 500);
            assert_eq!(authored.metadata, 17);
        });
    }
}
