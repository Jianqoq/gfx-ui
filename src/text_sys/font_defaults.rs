use cosmic_text::{Fallback, FontSystem, PlatformFallback, Stretch, Style, Weight};
use unicode_script::Script;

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

/// Preserve available generic mappings and repair only unavailable upstream defaults.
///
/// The official font database's native defaults precede the last-resort embedded sans/mono
/// choices. Never alias serif to an arbitrary proportional face: that made Agency FB win
/// over the installed Times New Roman and changed actual glyph widths, not just coverage.
pub(crate) fn configure_default_families(
    font_system: &mut cosmic_text::FontSystem,
    private_families: &[&str],
) {
    use cosmic_text::fontdb::{Database, Family};
    let platform = Database::new();
    let repairs = [Family::SansSerif, Family::Serif, Family::Monospace].map(|family| {
        (
            family,
            missing_family_replacement(font_system.db(), &platform, family, private_families),
        )
    });
    if repairs.iter().all(|(_, replacement)| replacement.is_none()) {
        return;
    }
    let db = font_system.db_mut();
    for (family, replacement) in repairs {
        if let Some(name) = replacement {
            match family {
                Family::SansSerif => db.set_sans_serif_family(name),
                Family::Serif => db.set_serif_family(name),
                Family::Monospace => db.set_monospace_family(name),
                _ => unreachable!("only the three UI generic families are repaired"),
            }
        }
    }
}

fn missing_family_replacement(
    db: &cosmic_text::fontdb::Database,
    platform: &cosmic_text::fontdb::Database,
    family: cosmic_text::fontdb::Family<'_>,
    private_families: &[&str],
) -> Option<String> {
    use cosmic_text::fontdb::{Family, Query};
    let public = |face: &cosmic_text::fontdb::FaceInfo| {
        face.families
            .iter()
            .all(|(name, _)| !private_families.contains(&name.as_str()))
    };
    let available = |family| {
        db.query(&Query {
            families: &[family],
            ..Default::default()
        })
        .and_then(|id| db.face(id))
        .is_some_and(public)
    };
    if available(family) {
        return None;
    }
    let preferred = platform.family_name(&family);
    if available(Family::Name(preferred)) {
        return Some(preferred.to_owned());
    }
    let monospaced = match family {
        Family::SansSerif => false,
        Family::Monospace => true,
        // No serif classification is available in FaceInfo. Retain the missing family
        // rather than falsely declaring an unrelated loaded face to be a serif face.
        _ => return None,
    };
    // Embedded-only font databases still need usable sans/mono defaults. Resolve ties by
    // family name, so inserting the same faces in another order cannot alter the choice.
    db.faces()
        .filter(|face| face.monospaced == monospaced && public(face))
        .filter_map(|face| face.families.first().map(|(name, _)| name))
        .min()
        .cloned()
}

/// Select the document locale before the owning window prepares any text.
pub(crate) fn with_text_locale(
    fonts: FontSystem,
    explicit: Option<&str>,
    private_families: &[&'static str],
) -> FontSystem {
    let locale = explicit
        .map(str::trim)
        .filter(|locale| !locale.is_empty())
        .unwrap_or_else(|| fonts.locale());
    let key = fallback_locale(locale);
    if key == fonts.locale() && private_families.is_empty() {
        return fonts;
    }
    let key = key.to_owned();
    let (_, mut database) = fonts.into_locale_and_db();
    if private_families.is_empty() {
        FontSystem::new_with_locale_and_db(key, database)
    } else {
        // Cosmic's separate monospaced fallback list runs before the forbidden-family
        // filter. Prevent private faces from joining that list before shaping starts.
        let hidden_monospace = database
            .faces()
            .filter(|face| {
                face.monospaced
                    && face
                        .families
                        .iter()
                        .any(|(name, _)| private_families.contains(&name.as_str()))
            })
            .cloned()
            .collect::<Vec<_>>();
        for mut face in hidden_monospace {
            database.remove_face(face.id);
            face.monospaced = false;
            database.push_face_info(face);
        }
        FontSystem::new_with_locale_and_db_and_fallback(
            key,
            database,
            WindowFallback {
                forbidden: PlatformFallback
                    .forbidden_fallback()
                    .iter()
                    .chain(private_families)
                    .copied()
                    .collect(),
            },
        )
    }
}

struct WindowFallback {
    forbidden: Vec<&'static str>,
}

impl Fallback for WindowFallback {
    fn common_fallback(&self) -> &[&'static str] {
        PlatformFallback.common_fallback()
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &self.forbidden
    }

    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        PlatformFallback.script_fallback(script, locale)
    }
}

/// Cosmic's platform Han fallback currently recognizes a short set of exact
/// keys. A regional document language must use the equivalent fallback key.
fn fallback_locale(locale: &str) -> &str {
    let mut subtags = locale.split(['-', '_']);
    let language = subtags.next().unwrap_or_default();
    if language.eq_ignore_ascii_case("ja") {
        return "ja";
    }
    if language.eq_ignore_ascii_case("ko") {
        return "ko";
    }
    if !language.eq_ignore_ascii_case("zh") {
        return locale;
    }

    let (mut traditional, mut simplified, mut hong_kong, mut taiwan) = (false, false, false, false);
    // Extension/private-use subtags do not describe the writing system.
    for subtag in subtags.take_while(|subtag| subtag.len() > 1) {
        traditional |= subtag.eq_ignore_ascii_case("Hant");
        simplified |= subtag.eq_ignore_ascii_case("Hans");
        hong_kong |= subtag.eq_ignore_ascii_case("HK");
        taiwan |= subtag.eq_ignore_ascii_case("TW");
    }
    if simplified {
        "zh-CN"
    } else if hong_kong {
        "zh-HK"
    } else if traditional || taiwan {
        "zh-TW"
    } else {
        locale
    }
}

#[cfg(test)]
mod tests;
