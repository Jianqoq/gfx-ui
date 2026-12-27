use super::*;
use cosmic_text::fontdb::{Database, Family as DbFamily, Query};

fn fonts(families: &[(&str, bool)]) -> cosmic_text::FontSystem {
    let mut seed = Database::new();
    seed.load_font_data(include_bytes!("../../../tests/fonts/Inter.ttf").to_vec());
    let face = seed.faces().next().unwrap().clone();
    let mut db = Database::new();
    // Controlled face metadata makes mapping policy independent of the installed font set.
    // These tests select families; actual glyph shapes are covered by native/browser captures.
    for (name, monospaced) in families {
        let mut candidate = face.clone();
        candidate.families = vec![(name.to_string(), face.families[0].1)];
        candidate.monospaced = *monospaced;
        db.push_face_info(candidate);
    }
    cosmic_text::FontSystem::new_with_locale_and_db("en-US".into(), db)
}
fn query(fonts: &cosmic_text::FontSystem, family: DbFamily<'_>) -> Option<cosmic_text::fontdb::ID> {
    fonts.db().query(&Query {
        families: &[family],
        ..Default::default()
    })
}
fn named_query(fonts: &cosmic_text::FontSystem, name: &str) -> cosmic_text::fontdb::ID {
    query(fonts, DbFamily::Name(name)).unwrap()
}
fn set_missing_generics(fonts: &mut cosmic_text::FontSystem) {
    let db = fonts.db_mut();
    db.set_sans_serif_family("Missing sans");
    db.set_serif_family("Missing serif");
    db.set_monospace_family("Missing mono");
}
#[test]
fn configured_resolvable_generic_families_survive_ui_initialization() {
    let mut fonts = fonts(&[
        ("First proportional", false),
        ("Chosen sans", false),
        ("Chosen serif", false),
        ("First mono", true),
        ("Chosen mono", true),
    ]);
    let db = fonts.db_mut();
    db.set_sans_serif_family("Chosen sans");
    db.set_serif_family("Chosen serif");
    db.set_monospace_family("Chosen mono");
    let families = [DbFamily::SansSerif, DbFamily::Serif, DbFamily::Monospace];
    let expected = families.map(|family| query(&fonts, family).unwrap());
    configure_default_families(&mut fonts, &[]);
    let actual = families.map(|family| query(&fonts, family).unwrap());
    assert_eq!(
        actual, expected,
        "UI initialization overwrote valid independent generic-family mappings"
    );
}
#[test]
fn unavailable_upstream_generics_prefer_the_available_database_defaults() {
    let defaults = Database::new();
    let generic = [DbFamily::SansSerif, DbFamily::Serif, DbFamily::Monospace];
    let names = generic.map(|family| defaults.family_name(&family).to_owned());
    let mut fonts = fonts(&[
        ("First unrelated proportional", false),
        ("First unrelated mono", true),
        (&names[0], false),
        (&names[1], false),
        (&names[2], true),
    ]);
    set_missing_generics(&mut fonts);
    let expected = names.each_ref().map(|name| named_query(&fonts, name));
    configure_default_families(&mut fonts, &[]);
    assert_eq!(
        generic.map(|family| query(&fonts, family).unwrap()),
        expected
    );
}
#[test]
fn embedded_only_sans_resolves_without_inventing_serif_or_monospace_faces() {
    let mut db = Database::new();
    db.load_font_data(include_bytes!("../../../tests/fonts/Inter.ttf").to_vec());
    let mut fonts = cosmic_text::FontSystem::new_with_locale_and_db("en-US".into(), db);
    set_missing_generics(&mut fonts);
    let expected = named_query(&fonts, "Inter");
    for _ in 0..2 {
        configure_default_families(&mut fonts, &[]);
        assert_eq!(query(&fonts, DbFamily::SansSerif), Some(expected));
        assert!(query(&fonts, DbFamily::Serif).is_none());
        assert!(query(&fonts, DbFamily::Monospace).is_none());
        validate_default_font(&fonts, Family::SansSerif).unwrap();
        assert!(validate_default_font(&fonts, Family::Serif).is_err());
        assert!(validate_default_font(&fonts, Family::Monospace).is_err());
    }
}
#[test]
fn last_resort_sans_and_monospace_selection_is_insertion_order_independent() {
    let families = [
        ("Z proportional", false),
        ("A proportional", false),
        ("Z mono", true),
        ("A mono", true),
    ];
    for reverse in [false, true] {
        let mut order = families;
        if reverse {
            order.reverse();
        }
        let mut fonts = fonts(&order);
        set_missing_generics(&mut fonts);
        let expected = [
            named_query(&fonts, "A proportional"),
            named_query(&fonts, "A mono"),
        ];
        configure_default_families(&mut fonts, &[]);
        assert_eq!(
            [
                query(&fonts, DbFamily::SansSerif).unwrap(),
                query(&fonts, DbFamily::Monospace).unwrap()
            ],
            expected
        );
        assert!(query(&fonts, DbFamily::Serif).is_none());
    }
}
#[test]
fn configure_default_families_on_empty_db_does_not_panic() {
    let mut fonts = fonts(&[]);
    configure_default_families(&mut fonts, &[]);
    assert_eq!(fonts.db().len(), 0);
    for family in [DbFamily::SansSerif, DbFamily::Serif, DbFamily::Monospace] {
        assert!(query(&fonts, family).is_none());
    }
}
#[test]
fn headless_context_uses_the_same_generic_family_policy_as_native_windows() {
    crate::testing::with_build_context(|ctx| {
        let generic = [DbFamily::SansSerif, DbFamily::Serif, DbFamily::Monospace];
        let before = generic.map(|family| query(ctx.font_system, family));
        configure_default_families(ctx.font_system, &[]);
        assert_eq!(
            generic.map(|family| query(ctx.font_system, family)),
            before,
            "headless text tests used different font mappings from actual windows"
        );
    });
}
#[test]
fn require_default_font_errors_when_unset() {
    let err = require_default_font(None).expect_err("unset default_font should fail");
    let message = err.to_string();
    assert!(message.contains("default_font must be set"));
    assert!(message.contains("Some(Family::SansSerif)"));
    assert!(!message.contains("WindowConfig::default()"));
}
#[test]
fn require_default_font_returns_configured_family() {
    let family = Family::Name("TestFont");
    assert_eq!(require_default_font(Some(family)).unwrap(), family);
}
#[test]
fn configuring_an_empty_database_reports_no_available_families() {
    let mut fonts = fonts(&[]);
    configure_default_families(&mut fonts, &[]);
    let err = validate_default_font(&fonts, Family::Name("NoSuchFont"))
        .expect_err("missing named font should fail validation");
    let message = err.to_string();
    assert!(message.contains("default font"), "{message}");
    assert!(message.contains("NoSuchFont"), "{message}");
    assert!(message.contains("available fonts: [(none)]"), "{message}");
}

#[test]
fn regional_document_languages_use_the_platform_han_keys() {
    for (document, expected) in [
        ("ja-JP", "ja"),
        ("JA_jp", "ja"),
        ("ko-KR", "ko"),
        ("zh-Hant", "zh-TW"),
        ("zh-Hant-HK", "zh-HK"),
        ("zh-tw", "zh-TW"),
        ("zh-Hans-HK", "zh-CN"),
        ("zh-x-hk", "zh-x-hk"),
        ("en-GB", "en-GB"),
        ("ar-SA", "ar-SA"),
    ] {
        assert_eq!(fallback_locale(document), expected, "{document}");
    }
}

#[test]
fn window_language_preserves_the_loaded_database_and_resolves_system_fallback() {
    let font_system = fonts(&[("Named embedded face", false)]);
    let mut database = font_system.into_locale_and_db().1;
    database.set_sans_serif_family("Named embedded face");
    let system = FontSystem::new_with_locale_and_db("ja-JP".into(), database);
    let id = named_query(&system, "Named embedded face");

    let localized = with_text_locale(system, None, &[]);
    assert_eq!(localized.locale(), "ja");
    assert_eq!(query(&localized, DbFamily::SansSerif), Some(id));

    let override_locale = with_text_locale(localized, Some("zh-Hant-HK"), &[]);
    assert_eq!(override_locale.locale(), "zh-HK");
    assert_eq!(query(&override_locale, DbFamily::SansSerif), Some(id));

    let unchanged = with_text_locale(override_locale, Some("  "), &[]);
    assert_eq!(unchanged.locale(), "zh-HK");
    assert_eq!(query(&unchanged, DbFamily::SansSerif), Some(id));
}

#[test]
fn private_faces_are_named_targets_without_competing_for_implicit_fallback() {
    use cosmic_text::{Attrs, Buffer, Metrics, Shaping};

    let mut loaded = fonts(&[
        ("AAA optical sans", false),
        ("AAA optical mono", true),
        ("Public sans", false),
        ("Public mono", true),
    ]);
    set_missing_generics(&mut loaded);
    let private = ["AAA optical sans", "AAA optical mono"];
    let mut loaded = with_text_locale(loaded, None, &private);
    configure_default_families(&mut loaded, &private);
    for (generic, name) in [
        (DbFamily::SansSerif, "Public sans"),
        (DbFamily::Monospace, "Public mono"),
    ] {
        assert_eq!(query(&loaded, generic), Some(named_query(&loaded, name)));
    }
    let private_id = named_query(&loaded, "AAA optical mono");
    assert!(!loaded.is_monospace(private_id));
    let mut buffer = Buffer::new(&mut loaded, Metrics::new(16., 24.));
    buffer.set_text(
        "A",
        &Attrs::new().family(DbFamily::Name("Unloaded family")),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(&mut loaded, false);
    assert!(buffer.layout_runs().any(|run| !run.glyphs.is_empty()));
    assert!(
        buffer
            .layout_runs()
            .all(|run| run.glyphs.iter().all(|glyph| {
                !private
                    .iter()
                    .any(|name| glyph.font_id == named_query(&loaded, name))
            }))
    );
    buffer.set_text(
        "A",
        &Attrs::new().family(DbFamily::Name("AAA optical mono")),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(&mut loaded, false);
    assert_eq!(
        buffer.layout_runs().next().unwrap().glyphs[0].font_id,
        private_id
    );
}
