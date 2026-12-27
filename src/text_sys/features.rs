/// Four-byte OpenType feature tag owned by gfx_ui's public text API.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FontFeatureTag([u8; 4]);

impl FontFeatureTag {
    pub const fn new(bytes: [u8; 4]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(self) -> [u8; 4] {
        self.0
    }

    pub const TABULAR_NUMBERS: Self = Self::new(*b"tnum");
}

/// One OpenType feature value.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FontFeature {
    pub tag: FontFeatureTag,
    pub value: u32,
}

/// Static OpenType shaping features for a [`Text`](crate::elements::Text) element.
///
/// gfx_ui owns this contract so applications do not depend on Cosmic Text types. Repeated writes
/// to one tag replace its previous value, keeping shaping deterministic.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct FontFeatures {
    features: Vec<FontFeature>,
}

impl FontFeatures {
    pub const fn new() -> Self {
        Self {
            features: Vec::new(),
        }
    }

    pub fn set(&mut self, tag: FontFeatureTag, value: u32) -> &mut Self {
        if let Some(feature) = self.features.iter_mut().find(|feature| feature.tag == tag) {
            feature.value = value;
        } else {
            self.features.push(FontFeature { tag, value });
        }
        self
    }

    pub fn enable(&mut self, tag: FontFeatureTag) -> &mut Self {
        self.set(tag, 1)
    }

    pub fn disable(&mut self, tag: FontFeatureTag) -> &mut Self {
        self.set(tag, 0)
    }

    pub fn with(mut self, tag: FontFeatureTag, value: u32) -> Self {
        self.set(tag, value);
        self
    }

    pub fn with_enabled(mut self, tag: FontFeatureTag) -> Self {
        self.enable(tag);
        self
    }

    pub fn tabular_numbers() -> Self {
        Self::new().with_enabled(FontFeatureTag::TABULAR_NUMBERS)
    }

    pub fn features(&self) -> &[FontFeature] {
        &self.features
    }

    pub(crate) fn to_cosmic(&self) -> cosmic_text::FontFeatures {
        let mut features = cosmic_text::FontFeatures::new();
        for feature in &self.features {
            features.set(
                cosmic_text::FeatureTag::new(&feature.tag.as_bytes()),
                feature.value,
            );
        }
        features
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_tag_updates_replace_instead_of_duplicate() {
        let tag = FontFeatureTag::new(*b"ss01");
        let features = FontFeatures::new().with(tag, 1).with(tag, 0);

        assert_eq!(features.features(), &[FontFeature { tag, value: 0 }]);
    }

    #[test]
    fn tabular_numbers_enables_tnum() {
        assert_eq!(
            FontFeatures::tabular_numbers().features(),
            &[FontFeature {
                tag: FontFeatureTag::TABULAR_NUMBERS,
                value: 1,
            }]
        );
    }
}
