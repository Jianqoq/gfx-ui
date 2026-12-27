//! Resolve physical static faces without changing authored text declarations.
use cosmic_text::{
    Attrs, FontSystem, fontdb,
    skrifa::{FontRef, MetadataProvider, Tag},
};

/// Fontdb already implements family/style/stretch/nearest-weight selection. Cosmic's default
/// fallback can discard that selected static face when its weight differs from the request.
/// Resolve only the shaping attribute, so declarations and inherited rich-span values stay intact.
pub(super) fn resolve_weight(attrs: &mut Attrs<'_>, fonts: &FontSystem) {
    let db = fonts.db();
    let Some(face) = db
        .query(&fontdb::Query {
            families: &[attrs.family],
            weight: attrs.weight,
            stretch: attrs.stretch,
            style: attrs.style,
        })
        .and_then(|id| db.face(id))
    else {
        return;
    };
    if face.weight != attrs.weight {
        let is_static = db.with_face_data(face.id, |bytes, index| {
            FontRef::from_index(bytes, index)
                .ok()
                .map(|font| font.axes().get_by_tag(Tag::new(b"wght")).is_none())
        });
        if is_static == Some(Some(true)) {
            attrs.weight = face.weight;
        }
    }
}
mod fallback;
mod inline_locales;
pub(super) use fallback::FallbackProjection;
pub(super) use inline_locales::InlineFallbacks;
#[cfg(test)]
mod tests;
