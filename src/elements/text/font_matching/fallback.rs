//! Resolve a requested script-family order into physical faces before Cosmic shapes the text.
use super::inline_locales::{InlineFallbacks, Locale, Scan};
use crate::text::{Family, OpticalFontFamily};
use cosmic_text::{
    Attrs, AttrsList, Buffer, BufferLine, Font, FontSystem, fontdb,
    skrifa::{FontRef, MetadataProvider, Tag},
};
use rustc_hash::FxHashMap;
use std::{borrow::Cow, cmp::Reverse, ops::Range, sync::Arc};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub(in crate::elements::text) struct FallbackProjection {
    authored: Vec<(usize, AttrsList)>,
    ready: bool,
}

impl FallbackProjection {
    /// Return the authoritative style lists before edits can split or extend their ranges.
    pub(crate) fn restore(&mut self, buffer: &mut Buffer) -> bool {
        self.ready = false;
        let restored = !self.authored.is_empty();
        for (index, authored) in self.authored.drain(..) {
            buffer.lines[index].set_attrs_list(authored);
        }
        restored
    }

    pub(crate) fn prepare(
        &mut self,
        buffer: &mut Buffer,
        family: Family,
        fallback_locale: Option<&str>,
        inline: &InlineFallbacks,
        fonts: &mut FontSystem,
    ) {
        if self.ready {
            return;
        }
        self.ready = true;
        let Family::Optical(family) = family else {
            return;
        };
        let Some(policy) = family.preferred_fallbacks() else {
            return;
        };
        let latin = !policy
            .script_fallback(
                Script::Latin,
                fallback_locale.unwrap_or_else(|| fonts.locale()),
            )
            .is_empty();
        let skip_ascii = !latin && inline.is_empty();
        if skip_ascii && buffer.lines.iter().all(|line| line.text().is_ascii()) {
            return;
        }
        // Resolve the retained text scope before selecting missing script clusters.
        // The window font database stays shared with siblings and keeps its own locale.
        let locale =
            fallback_locale.map_or_else(|| Cow::Owned(fonts.locale().to_owned()), Cow::Borrowed);
        let mut resolver = Resolver {
            family,
            policy,
            candidates: FxHashMap::default(),
            coverage: FxHashMap::default(),
        };
        let mut scoped = inline.scan();
        for (index, line) in buffer.lines.iter_mut().enumerate() {
            if skip_ascii && line.text().is_ascii() {
                continue;
            }
            if let Some(resolved) = resolver.line(line, index, &locale, &mut scoped, fonts) {
                self.authored.push((index, line.attrs_list().clone()));
                line.set_attrs_list(resolved);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Request {
    name: &'static str,
    weight: fontdb::Weight,
    style: fontdb::Style,
    stretch: fontdb::Stretch,
    fallback: bool,
}

struct Candidate {
    font: Arc<Font>,
    index: u32,
    weight: fontdb::Weight,
}

impl Candidate {
    fn load(fonts: &mut FontSystem, request: Request) -> Option<Self> {
        let db = fonts.db();
        let id = db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(request.name)],
            weight: request.weight,
            style: request.style,
            stretch: request.stretch,
        })?;
        let mut face = db.face(id)?;
        let variable = |id| {
            db.with_face_data(id, |data, index| {
                FontRef::from_index(data, index)
                    .ok()
                    .is_some_and(|font| font.axes().get_by_tag(Tag::new(b"wght")).is_some())
            })
            .unwrap_or(false)
        };
        // The family's style and stretch follow fontdb. Within that result, keep a
        // variable face or select the nearest installed static weight (heavier on ties).
        if request.fallback && face.weight != request.weight && !variable(id) {
            face = db
                .faces()
                .filter(|candidate| {
                    candidate.style == face.style
                        && candidate.stretch == face.stretch
                        && candidate
                            .families
                            .iter()
                            .any(|(name, _)| name == request.name)
                })
                .min_by_key(|candidate| {
                    (
                        candidate.weight.0.abs_diff(request.weight.0),
                        Reverse(candidate.weight.0),
                    )
                })
                .unwrap_or(face);
        }
        let index = face.index;
        let id = face.id;
        let weight = if face.weight == request.weight || variable(id) {
            request.weight
        } else {
            face.weight
        };
        let font = fonts.get_font(id, weight)?;
        Some(Self {
            font,
            index,
            weight,
        })
    }

    fn covers(&self, coverage: &mut FxHashMap<(fontdb::ID, char), bool>, cluster: &str) -> bool {
        let map = FontRef::from_index(self.font.data(), self.index)
            .ok()
            .map(|font| font.charmap());
        cluster
            .chars()
            .filter(|c| !matches!(c, '\u{200c}' | '\u{200d}'))
            .all(|c| {
                *coverage.entry((self.font.id(), c)).or_insert_with(|| {
                    map.as_ref()
                        .is_some_and(|map| map.map(c).is_some_and(|glyph| glyph.to_u32() != 0))
                })
            })
    }
}

struct Resolver {
    family: &'static OpticalFontFamily,
    policy: &'static dyn cosmic_text::Fallback,
    candidates: FxHashMap<Request, Option<Candidate>>,
    coverage: FxHashMap<(fontdb::ID, char), bool>,
}

impl Resolver {
    fn line(
        &mut self,
        line: &BufferLine,
        index: usize,
        default_locale: &str,
        scoped: &mut Scan<'_>,
        fonts: &mut FontSystem,
    ) -> Option<AttrsList> {
        let authored = line.attrs_list();
        let mut boundaries = authored
            .spans_iter()
            .flat_map(|(range, _)| [range.start, range.end])
            .peekable();
        let mut pending: Option<(Range<usize>, Attrs<'_>)> = None;
        let mut resolved: Option<AttrsList> = None;
        for (start, cluster) in line.text().grapheme_indices(true) {
            let end = start + cluster.len();
            while boundaries.next_if(|boundary| *boundary <= start).is_some() {}
            // An authored boundary inside the cluster is authoritative.
            let replacement = if boundaries.peek().is_some_and(|boundary| *boundary < end) {
                None
            } else {
                let locale = match scoped.at(index, start, end) {
                    Locale::Inherited => Some(default_locale),
                    Locale::Explicit(locale) => Some(locale),
                    Locale::Boundary => None,
                };
                locale.and_then(|locale| {
                    self.cluster(authored.get_span(start), cluster, locale, fonts)
                })
            };
            match (&mut pending, replacement) {
                (Some((range, attrs)), Some(replacement)) if *attrs == replacement => {
                    range.end = end;
                }
                (_, replacement) => {
                    if let Some((range, attrs)) = pending.take() {
                        resolved
                            .get_or_insert_with(|| authored.clone())
                            .add_span(range, &attrs);
                    }
                    pending = replacement.map(|attrs| (start..end, attrs));
                }
            }
        }
        if let Some((range, attrs)) = pending {
            resolved
                .get_or_insert_with(|| authored.clone())
                .add_span(range, &attrs);
        }
        resolved
    }

    fn cluster<'a>(
        &mut self,
        mut attrs: Attrs<'a>,
        cluster: &str,
        locale: &str,
        fonts: &mut FontSystem,
    ) -> Option<Attrs<'a>> {
        let name = self.family.prepared_name(attrs.family)?;
        let script = cluster.chars().map(|c| c.script()).find(|script| {
            !matches!(script, Script::Common | Script::Inherited | Script::Unknown)
        })?;
        let preferred = self.policy.script_fallback(script, locale);
        if preferred.is_empty() {
            return None;
        }
        let request = Request {
            name,
            weight: attrs.weight,
            style: attrs.style,
            stretch: attrs.stretch,
            fallback: false,
        };
        if self.coverage_for(request, cluster, fonts).is_some() {
            return None;
        }
        for &name in preferred.iter().chain(self.policy.common_fallback()) {
            if !self.policy.forbidden_fallback().contains(&name)
                && let Some(weight) = self.coverage_for(
                    Request {
                        name,
                        fallback: true,
                        ..request
                    },
                    cluster,
                    fonts,
                )
            {
                attrs.family = fontdb::Family::Name(name);
                attrs.weight = weight;
                return Some(attrs);
            }
        }
        None
    }

    fn coverage_for(
        &mut self,
        request: Request,
        cluster: &str,
        fonts: &mut FontSystem,
    ) -> Option<fontdb::Weight> {
        let candidate = self
            .candidates
            .entry(request)
            .or_insert_with(|| Candidate::load(fonts, request))
            .as_ref()?;
        candidate
            .covers(&mut self.coverage, cluster)
            .then_some(candidate.weight)
    }
}
