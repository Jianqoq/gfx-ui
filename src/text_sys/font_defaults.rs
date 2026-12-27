use cosmic_text::{Stretch, Style, Weight};

use crate::text_sys::family::Family;

/// Require [`crate::window::window::WindowConfig::default_font`] to be set before opening a window.
pub(crate) fn require_default_font(config: Option<Family>) -> anyhow::Result<Family> {
    config.ok_or_else(|| {
        // `WindowConfig::default()` intentionally leaves this choice unset, so the diagnostic
        // must direct callers to an explicit family instead of suggesting the default config.
        anyhow::anyhow!(
            "WindowConfig.default_font must be set before opening the window; \
             assign Some(family) explicitly, for example Some(Family::SansSerif)"
        )
    })
}

/// Ensure the default font family can be selected from the window font database.
pub(crate) fn validate_default_font(
    font_system: &cosmic_text::FontSystem,
    family: Family,
) -> anyhow::Result<()> {
    let id = font_system.db().query(&cosmic_text::fontdb::Query {
        families: &[family.to_cosmic()],
        weight: Weight::NORMAL,
        stretch: Stretch::Normal,
        style: Style::Normal,
    });
    if id.is_none() {
        let available = list_available_font_families(font_system);
        let available_list = if available.is_empty() {
            "(none)".to_string()
        } else {
            available.join(", ")
        };
        anyhow::bail!(
            "default font {family:?} is not available; available fonts: [{available_list}]; \
             load matching fonts via Window::load_fonts or Window::load_font_files"
        );
    }
    Ok(())
}

fn list_available_font_families(font_system: &cosmic_text::FontSystem) -> Vec<String> {
    let mut names: Vec<String> = font_system
        .db()
        .faces()
        .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Align cosmic-text generic families with faces actually present in the font database.
///
/// `FontSystem::new_with_fonts` still defaults sans-serif to "Open Sans" and monospace to
/// "Noto Sans Mono". When only a small embedded font set is loaded, `Family::SansSerif` would
/// never match until these defaults are repointed.
pub(crate) fn configure_default_families(font_system: &mut cosmic_text::FontSystem) {
    let sans = font_system
        .db()
        .faces()
        .find(|face| !face.monospaced)
        .and_then(|face| face.families.first().map(|(name, _)| name.clone()));
    let mono = font_system
        .db()
        .faces()
        .find(|face| face.monospaced)
        .and_then(|face| face.families.first().map(|(name, _)| name.clone()));

    let db = font_system.db_mut();
    if let Some(sans) = sans {
        db.set_sans_serif_family(&sans);
        db.set_serif_family(&sans);
    } else {
        log::warn!("no proportional font loaded; Family::SansSerif will not resolve");
    }
    if let Some(mono) = mono {
        db.set_monospace_family(&mono);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // new_with_fonts([]) still discovers system fonts, even without extra sources.
        let mut font_system = cosmic_text::FontSystem::new_with_locale_and_db(
            "en-US".into(),
            cosmic_text::fontdb::Database::new(),
        );
        configure_default_families(&mut font_system);
        assert_eq!(font_system.db().faces().count(), 0);
        let err = validate_default_font(&font_system, Family::Name("NoSuchFont"))
            .expect_err("missing named font should fail validation");
        let message = err.to_string();
        assert!(message.contains("default font"), "{message}");
        assert!(message.contains("NoSuchFont"), "{message}");
        assert!(message.contains("available fonts: [(none)]"), "{message}");
    }
}
