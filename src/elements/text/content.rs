//! A single owned source binding, shared by plain and styled Text content.
use super::{Text, TextAttr};
use crate::{
    build::Widget,
    text::{RichText, TextSpan},
    utils::state::handle_arg,
    var::{VarArg, Variable},
};
use cosmic_text::{Attrs, AttrsList, Buffer, Metrics, Shaping};

pub(super) fn buffer_text(buffer: &Buffer) -> String {
    let mut text = String::new();
    for line in &buffer.lines {
        text.push_str(line.text());
        text.push_str(line.ending().as_str());
    }
    text
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TextContentAuthority {
    Property,
    Buffer,
}
#[derive(Clone)]
pub(super) enum TextSource {
    Plain(Variable<String>),
    Rich(Variable<RichText>),
}
impl Default for TextSource {
    fn default() -> Self {
        Self::Plain(String::new().into())
    }
}
fn span_attrs(span: &TextSpan, defaults: &Attrs<'static>, metrics: Metrics) -> Attrs<'static> {
    let style = &span.style;
    let mut attrs = defaults.clone().metadata(span.metadata);
    if let Some(value) = style.family {
        attrs = attrs.family(value.to_cosmic());
    }
    if let Some(value) = style.weight {
        attrs = attrs.weight(value.to_cosmic());
    }
    if let Some(value) = style.stretch {
        attrs = attrs.stretch(value.to_cosmic());
    }
    if style.italic {
        attrs = attrs.style(cosmic_text::Style::Italic);
    }
    if let Some(value) = style.letter_spacing {
        attrs = attrs.letter_spacing(value);
    }
    if let Some(value) = &style.font_features {
        attrs = attrs.font_features(value.to_cosmic());
    }
    if let Some(value) = style.color {
        attrs = attrs.color(cosmic_text::Color::rgba(value.r, value.g, value.b, value.a));
    }
    if style.font_size.is_some() || style.line_height.is_some() {
        attrs = attrs.metrics(Metrics::new(
            style.font_size.unwrap_or(metrics.font_size),
            style.line_height.unwrap_or(metrics.line_height),
        ));
    }
    attrs
}
fn metrics(attr: &TextAttr) -> Metrics {
    Metrics::new(attr.effective_font_size(), attr.effective_line_height())
}
impl TextSource {
    pub(super) fn apply(&self, buffer: &mut Buffer, attr: &TextAttr) {
        let defaults = attr.cosmic_attrs();
        let align = attr.align.map(|value| value.to_cosmic());
        match self {
            Self::Plain(value) => {
                buffer.set_text(&value.get(), &defaults, Shaping::Advanced, align)
            }
            Self::Rich(value) => {
                let value = value.get();
                // Cosmic's rich setter normalizes every paragraph ending to LF. Use the
                // same exact-source line splitter as plain Text, then attach span attributes
                // to those lines. This fixes copy/edit source loss without shaping per span.
                let source: String = value
                    .spans()
                    .iter()
                    .map(|span| span.text.as_str())
                    .collect();
                buffer.set_text(&source, &defaults, Shaping::Advanced, align);
                let mut offset = 0;
                let mut runs = value
                    .spans()
                    .iter()
                    .map(|span| {
                        let range = offset..offset + span.text.len();
                        offset = range.end;
                        (range, span_attrs(span, &defaults, metrics(attr)))
                    })
                    .peekable();
                let mut line_start = 0;
                for line in &mut buffer.lines {
                    let line_end = line_start + line.text().len();
                    let mut attrs = AttrsList::new(&defaults);
                    while let Some((range, style)) = runs.peek() {
                        if range.end <= line_start {
                            runs.next();
                            continue;
                        }
                        if range.start >= line_end {
                            break;
                        }
                        let start = range.start.max(line_start) - line_start;
                        let end = range.end.min(line_end) - line_start;
                        attrs.add_span(start..end, style);
                        if range.end <= line_end {
                            runs.next();
                        } else {
                            break;
                        }
                    }
                    line_start = line_end + line.ending().as_str().len();
                    line.set_attrs_list(attrs);
                }
            }
        }
        buffer.set_metrics(metrics(attr));
        buffer.set_wrap(attr.wrap.to_cosmic());
    }
}
impl Text {
    /// Plain content. Replaces and detaches any previous plain or rich source binding.
    pub fn text<'a>(&mut self, text: impl Into<VarArg<'a, String>>) -> &mut Self {
        if !matches!(self.props.content, TextSource::Plain(_)) {
            self.props.content = TextSource::default();
        }
        let TextSource::Plain(value) = &mut self.props.content else {
            unreachable!()
        };
        handle_arg(
            self.id,
            value,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::CONTENT_DIRTY,
            text,
        );
        self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        self
    }
    /// Styled content. One retained buffer owns wrapping, copy, selection and range geometry.
    /// Updating resolved defaults reapplies declarations without flattening their span styles.
    /// Replaces and detaches any previous plain or rich source binding.
    pub fn rich_text<'a>(&mut self, text: impl Into<VarArg<'a, RichText>>) -> &mut Self {
        if !matches!(self.props.content, TextSource::Rich(_)) {
            self.props.content = TextSource::Rich(RichText::default().into());
        }
        let TextSource::Rich(value) = &mut self.props.content else {
            unreachable!()
        };
        handle_arg(
            self.id,
            value,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::CONTENT_DIRTY,
            text,
        );
        self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        self
    }
    /// Direct buffer replacement. Call mark_edited after imperative mutations to transfer authority.
    pub fn set_buffer(&mut self, text: &str) {
        let mut buffer = self.buffer.borrow_mut();
        buffer.set_text(
            text,
            &self.props.attr.cosmic_attrs(),
            Shaping::Advanced,
            self.props.attr.align.map(|v| v.to_cosmic()),
        );
        buffer.set_metrics(metrics(&self.props.attr));
        buffer.set_wrap(self.props.attr.wrap.to_cosmic());
        drop(buffer);
        self.reconcile_content_selection();
    }
    fn reconcile_content_selection(&self) {
        if let Some(selection) = &self.selection {
            selection.handle.reset_pointer_sequence();
            selection.handle.reconcile_with_buffer();
        }
    }
    fn apply_source_buffer(&mut self) {
        self.props
            .content
            .apply(&mut self.buffer.borrow_mut(), &self.props.attr);
        self.reconcile_content_selection();
    }
    pub(super) fn rebuild_style_content(&mut self) {
        match self.content_authority.get() {
            TextContentAuthority::Property => self.apply_source_buffer(),
            TextContentAuthority::Buffer => {
                let value = buffer_text(&self.buffer.borrow());
                self.set_buffer(&value);
            }
        }
    }
    pub(super) fn materialize_property_content(&mut self) {
        self.content_authority.set(TextContentAuthority::Property);
        if let Some(selection) = &self.selection {
            selection.handle.clear();
        }
        self.apply_source_buffer();
        self.props.base.remove_dirty(Self::CONTENT_DIRTY);
        self.props
            .base
            .add_dirty(Self::BUFFER_EDITED | Self::PAINT_DIRTY);
    }
}
