use std::{
    collections::HashSet,
    fmt,
    hash::{Hash, Hasher},
    sync::OnceLock,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Name(&'static str),
    /// Select a prepared optical face at the resolved logical font size.
    Optical(&'static OpticalFontFamily),
    Serif,
    SansSerif,
    Cursive,
    Fantasy,
    Monospace,
}

/// A face with its optical axis fixed and other axes kept available.
/// The font's family name must be distinct from the source family and other instances.
pub struct OpticalFont {
    size: f32,
    name: &'static str,
}

impl OpticalFont {
    pub const fn new(size: f32, name: &'static str) -> Self {
        assert!(size.is_finite() && size > 0.0);
        Self { size, name }
    }

    pub(crate) const fn name(&self) -> &'static str {
        self.name
    }
}

/// Static optical instances for a named font. Set the upper limit to that font's
/// maximum optical size. Unlisted sizes use the source family unless the family
/// supplies a prepared size grid.
pub struct OpticalFontFamily {
    base: &'static str,
    max: f32,
    faces: &'static [OpticalFont],
    names: OnceLock<HashSet<&'static str>>,
    size_resolution: Option<u16>,
    sources: &'static [&'static [u8]],
    fallback: Option<&'static dyn cosmic_text::Fallback>,
}

impl OpticalFontFamily {
    pub const fn new(
        base: &'static str,
        max: f32,
        faces: &'static [OpticalFont],
        sources: &'static [&'static [u8]],
    ) -> Self {
        assert!(max.is_finite() && max > 0.0);
        let mut i = 0;
        while i < faces.len() {
            assert!(faces[i].size <= max);
            assert!(i == 0 || faces[i - 1].size < faces[i].size);
            i += 1;
        }
        Self {
            base,
            max,
            faces,
            names: OnceLock::new(),
            size_resolution: None,
            sources,
            fallback: None,
        }
    }

    /// Round logical font sizes to this number of samples per pixel before looking up
    /// a prepared face. The source family still handles sizes without a prepared sample.
    pub const fn with_size_resolution(mut self, samples_per_pixel: u16) -> Self {
        assert!(samples_per_pixel > 0);
        self.size_resolution = Some(samples_per_pixel);
        self
    }

    /// Prefer these installed script families when the selected face lacks a cluster.
    /// The supplied lists are checked in order, with a real face chosen within each family.
    pub const fn with_preferred_fallbacks(
        mut self,
        fallback: &'static dyn cosmic_text::Fallback,
    ) -> Self {
        self.fallback = Some(fallback);
        self
    }

    pub(crate) fn preferred_fallbacks(&self) -> Option<&'static dyn cosmic_text::Fallback> {
        self.fallback
    }

    pub(crate) fn prepared_name(&self, family: cosmic_text::Family<'_>) -> Option<&'static str> {
        let cosmic_text::Family::Name(name) = family else {
            return None;
        };
        if name == self.base {
            return Some(self.base);
        }
        self.names
            .get_or_init(|| self.faces.iter().map(OpticalFont::name).collect())
            .get(name)
            .copied()
    }

    pub(crate) const fn faces(&self) -> &'static [OpticalFont] {
        self.faces
    }

    pub(crate) fn sources(&self) -> impl Iterator<Item = cosmic_text::fontdb::Source> + '_ {
        self.sources
            .iter()
            .map(|bytes| cosmic_text::fontdb::Source::Binary(std::sync::Arc::new(*bytes)))
    }

    fn face_at(&self, size: f32) -> Option<&'static OpticalFont> {
        let size = size.min(self.max);
        let size = self
            .size_resolution
            .map_or(size, |resolution| {
                let resolution = f64::from(resolution);
                ((f64::from(size) * resolution).round() / resolution) as f32
            })
            .min(self.max);
        self.faces
            .binary_search_by(|face| face.size.total_cmp(&size))
            .ok()
            .map(|index| &self.faces[index])
    }
}

impl fmt::Debug for OpticalFontFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpticalFontFamily")
            .field("base", &self.base)
            .field("max", &self.max)
            .finish_non_exhaustive()
    }
}

impl PartialEq for OpticalFontFamily {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for OpticalFontFamily {}
impl Hash for OpticalFontFamily {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::ptr::from_ref(self).hash(state);
    }
}

impl Family {
    pub(crate) fn to_cosmic(self) -> cosmic_text::Family<'static> {
        match self {
            Self::Name(name) => cosmic_text::Family::Name(name),
            Self::Optical(family) => cosmic_text::Family::Name(family.base),
            Self::Serif => cosmic_text::Family::Serif,
            Self::SansSerif => cosmic_text::Family::SansSerif,
            Self::Cursive => cosmic_text::Family::Cursive,
            Self::Fantasy => cosmic_text::Family::Fantasy,
            Self::Monospace => cosmic_text::Family::Monospace,
        }
    }

    pub(crate) fn at_size(
        self,
        size: f32,
        fonts: &cosmic_text::FontSystem,
    ) -> cosmic_text::Family<'static> {
        if let Self::Optical(optical) = self
            && size.is_finite()
            && let Some(face) = optical.face_at(size)
        {
            let family = cosmic_text::Family::Name(face.name());
            if fonts
                .db()
                .query(&cosmic_text::fontdb::Query {
                    families: &[family],
                    ..Default::default()
                })
                .is_some()
            {
                return family;
            }
        }
        self.to_cosmic()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACES: &[OpticalFont] = &[
        OpticalFont::new(17., "Prepared 17"),
        OpticalFont::new(17.015625, "Prepared 17 and one sample"),
        OpticalFont::new(32., "Prepared upper limit"),
    ];
    static EXACT: OpticalFontFamily = OpticalFontFamily::new("Original", 32., FACES, &[]);
    static SAMPLED: OpticalFontFamily =
        OpticalFontFamily::new("Original", 32., FACES, &[]).with_size_resolution(64);

    #[test]
    fn sampled_optical_family_resolves_fractional_sizes_and_keeps_original_fallback() {
        let name = |family: &OpticalFontFamily, size| family.face_at(size).map(OpticalFont::name);
        assert_eq!(name(&EXACT, 17.003), None);
        assert_eq!(name(&SAMPLED, 17.003), Some("Prepared 17"));
        assert_eq!(name(&SAMPLED, 17.013), Some("Prepared 17 and one sample"));
        assert_eq!(name(&SAMPLED, 40.0), Some("Prepared upper limit"));
        assert_eq!(name(&SAMPLED, 13.999), None);
        assert_eq!(name(&SAMPLED, 19.), None);
        assert_eq!(
            SAMPLED.prepared_name(cosmic_text::Family::Name("Prepared 17")),
            Some("Prepared 17")
        );
        assert_eq!(
            SAMPLED.prepared_name(cosmic_text::Family::Name("Other family")),
            None
        );
    }
}
