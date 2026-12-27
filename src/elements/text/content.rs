//! Logical content and validated typography share one retained buffer with explicit authority.
use super::{Text, TextAttr, font_matching::InlineFallbacks};
use crate::{
    build::Widget,
    text::RichText,
    utils::state::handle_arg,
    var::{VarArg, Variable},
};
use cosmic_text::{Attrs, Buffer, FontSystem, Metrics, Shaping};
mod styles;
use styles::Styles;

pub(crate) fn buffer_text(buffer: &Buffer) -> String {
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
fn metrics(attr: &TextAttr) -> Metrics {
    Metrics::new(attr.effective_font_size(), attr.effective_line_height())
}
impl TextSource {
    pub(super) fn composes_inline_leading(&self) -> bool {
        let Self::Rich(value) = self else {
            return false;
        };
        value.get().spans().iter().any(|span| {
            let style = &span.style;
            style.font_size.is_some()
                || style.line_height.is_some()
                || style.family.is_some()
                || style.weight.is_some()
                || style.stretch.is_some()
                || style.italic
        })
    }

    fn inline_fallbacks(&self, buffer: &Buffer) -> InlineFallbacks {
        match self {
            Self::Plain(_) => InlineFallbacks::default(),
            Self::Rich(value) => InlineFallbacks::from_spans(buffer, value.get().spans()),
        }
    }

    pub(super) fn apply_text(
        &self,
        buffer: &mut Buffer,
        defaults: &Attrs<'static>,
        attr: &TextAttr,
    ) {
        let align = attr.cosmic_align();
        match self {
            Self::Plain(value) => buffer.set_text(&value.get(), defaults, Shaping::Advanced, align),
            Self::Rich(value) => {
                // Rich text uses the same exact-source splitter as plain text. In particular,
                // Cosmic's rich setter must not normalize authored paragraph endings to LF.
                let value = value.get();
                let source: String = value
                    .spans()
                    .iter()
                    .map(|span| span.text.as_str())
                    .collect();
                buffer.set_text(&source, defaults, Shaping::Advanced, align);
            }
        }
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
        let mut attrs = self.props.attr.cosmic_attrs();
        // Preserve the selected face until the next typography change. Marking all
        // typography dirty here would erase manually authored spans after a replacement.
        if !self.props.base.is_dirty(Self::TEXT_DIRTY)
            && let Some((family, weight)) = self.prepared_font
        {
            attrs.family = family;
            attrs.weight = weight;
        }
        let mut buffer = self.buffer.borrow_mut();
        self.flow.borrow_mut().restore_fallbacks(&mut buffer);
        buffer.set_text(
            text,
            &attrs,
            Shaping::Advanced,
            self.props.attr.cosmic_align(),
        );
        buffer.set_metrics(metrics(&self.props.attr));
        buffer.set_wrap(self.props.attr.wrap.to_cosmic());
        drop(buffer);
        {
            let mut flow = self.flow.borrow_mut();
            flow.inline_fallbacks.clear();
            flow.invalidate();
        }
        self.reconcile_content_selection();
    }

    pub(super) fn has_rich_property(&self) -> bool {
        self.content_authority.get() == TextContentAuthority::Property
            && matches!(self.props.content, TextSource::Rich(_))
    }

    pub(super) fn reconcile_content_selection(&self) {
        if let Some(selection) = &self.selection {
            selection.handle.reset_pointer_sequence();
            selection.handle.reconcile_with_buffer();
        }
    }

    pub(super) fn clear_property_selection(&self) {
        if let Some(selection) = &self.selection {
            selection.handle.clear();
        }
        self.reconcile_content_selection();
    }

    pub(super) fn materialize_logical_content(&mut self) {
        let attr = &self.props.attr;
        let mut buffer = self.buffer.borrow_mut();
        self.flow.borrow_mut().restore_fallbacks(&mut buffer);
        self.props
            .content
            .apply_text(&mut buffer, &attr.cosmic_attrs(), attr);
        buffer.set_metrics(metrics(attr));
        buffer.set_wrap(attr.wrap.to_cosmic());
        {
            let mut flow = self.flow.borrow_mut();
            flow.inline_fallbacks = self.props.content.inline_fallbacks(&buffer);
            flow.invalidate();
        }
        drop(buffer);
        // Consume the old input before publishing selection changes. A callback may publish
        // newer content or edit the buffer, and that notification/authority must survive.
        self.props.base.remove_dirty(Self::CONTENT_DIRTY);
        self.content_authority.set(TextContentAuthority::Property);
        self.props
            .base
            .add_dirty(Self::TEXT_DIRTY | Self::BUFFER_EDITED | Self::PAINT_DIRTY);
        self.clear_property_selection();
        // The handle needs characters before a font/layout context exists; typography stays dirty.
    }

    pub(super) fn materialize_property_content(
        &mut self,
        fonts: &mut FontSystem,
    ) -> anyhow::Result<()> {
        let styles = Styles::prepare(
            &self.props.content,
            &self.props.attr,
            self.effective_line_height_rule(),
            fonts,
        )?;
        let mut buffer = self.buffer.borrow_mut();
        self.prepared_font =
            Some(styles.apply(&mut buffer, &self.props.attr, Some(&self.props.content)));
        self.flow.borrow_mut().inline_fallbacks = self.props.content.inline_fallbacks(&buffer);
        drop(buffer);
        self.content_authority.set(TextContentAuthority::Property);
        Ok(())
    }

    pub(super) fn rebuild_style_content(&mut self, fonts: &mut FontSystem) -> anyhow::Result<()> {
        let styles = match self.content_authority.get() {
            TextContentAuthority::Property => Styles::prepare(
                &self.props.content,
                &self.props.attr,
                self.effective_line_height_rule(),
                fonts,
            )?,
            TextContentAuthority::Buffer => Styles::plain(&self.props.attr, fonts),
        };
        // Typography updates never re-concatenate or replace the authoritative characters.
        self.prepared_font =
            Some(styles.apply(&mut self.buffer.borrow_mut(), &self.props.attr, None));
        Ok(())
    }
}
