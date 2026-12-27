//! Optional password layout. Ordinary Text retains its single source buffer.
//! Display bullets represent grapheme clusters, independently of UTF-16 accessibility masking.
//! Editing addresses real UTF-8 boundaries; original glyphs never enter masked measurement/paint.
use super::{Text, TextAttr, TextSelection};
use crate::{
    build::Widget,
    var::{VarCellArg, VariableCell},
};
use cosmic_text::{Buffer, Cursor, FontSystem, Motion, Shaping};
use std::{cell::RefCell, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

#[cfg(test)]
mod tests;

pub(super) const BULLET: char = '•';
#[derive(Default)]
pub(super) struct Obscuring {
    pub enabled: VariableCell<bool>,
    pub buffer: Option<Rc<RefCell<Buffer>>>,
}
impl Obscuring {
    pub fn prepare(&mut self, source: &Buffer, attr: &TextAttr, fonts: &FontSystem) {
        if !self.enabled.get() {
            self.buffer = None;
            return;
        }
        let mut mask = String::new();
        for line in &source.lines {
            mask.extend(std::iter::repeat_n(
                BULLET,
                line.text().graphemes(true).count(),
            ));
            mask.push_str(line.ending().as_str());
        }
        let buffer = self
            .buffer
            .get_or_insert_with(|| Rc::new(RefCell::new(Buffer::new_empty(source.metrics()))));
        let mut buffer = buffer.borrow_mut();
        let mut attrs = attr.resolved_cosmic_attrs(fonts);
        super::font_matching::resolve_weight(&mut attrs, fonts);
        buffer.set_text(&mask, &attrs, Shaping::Advanced, attr.cosmic_align());
        buffer.set_metrics(source.metrics());
        buffer.set_direction(source.direction());
        buffer.set_wrap(attr.wrap.to_cosmic());
        buffer.set_ellipsize(attr.ellipsize.get().to_cosmic());
    }
    pub fn project(&self, source: &Buffer, cursor: Cursor) -> Option<Cursor> {
        let text = source.lines.get(cursor.line)?.text();
        if cursor.index > text.len() || !text.is_char_boundary(cursor.index) {
            return None;
        }
        Some(if self.enabled.get() {
            Cursor {
                index: text
                    .grapheme_indices(true)
                    .take_while(|(start, _)| *start < cursor.index)
                    .count()
                    * BULLET.len_utf8(),
                ..cursor
            }
        } else {
            cursor
        })
    }
    pub fn range(&self, source: &Buffer, range: TextSelection) -> Option<TextSelection> {
        Some(TextSelection::new(
            match range.anchor() {
                Some(cursor) => Some(self.project(source, cursor)?),
                None => None,
            },
            match range.active() {
                Some(cursor) => Some(self.project(source, cursor)?),
                None => None,
            },
        ))
    }
    pub fn source_cursor(&self, source: &Buffer, cursor: Cursor) -> Option<Cursor> {
        if !self.enabled.get() {
            return Some(cursor);
        }
        let text = source.lines.get(cursor.line)?.text();
        if !cursor.index.is_multiple_of(BULLET.len_utf8()) {
            return None;
        }
        let target = cursor.index / BULLET.len_utf8();
        // A displayed bullet addresses one complete source cluster, never a partial surrogate,
        // combining sequence or emoji ZWJ sequence. Accessibility has a separate UTF-16 mask.
        let (index, _) = text
            .grapheme_indices(true)
            .chain(std::iter::once((text.len(), "")))
            .nth(target)?;
        Some(Cursor { index, ..cursor })
    }
    pub fn motion(
        &self,
        source: &Buffer,
        fonts: &mut FontSystem,
        active: Cursor,
        preferred: super::flow::CaretColumn,
        motion: Motion,
        flow: &mut super::flow::Prepared,
    ) -> Option<(Cursor, super::flow::CaretColumn)> {
        let text = source.lines.get(active.line)?.text();
        let line_end = |line: usize| {
            source
                .lines
                .get(line)
                .map(|value| Cursor::new(line, value.text().len()))
        };
        let cursor = match motion {
            Motion::Previous | Motion::Left => text
                .grapheme_indices(true)
                .rev()
                .find(|(index, _)| *index < active.index)
                .map(|(index, _)| Cursor::new(active.line, index))
                .or_else(|| active.line.checked_sub(1).and_then(line_end))
                .unwrap_or(active),
            Motion::Next | Motion::Right => text
                .grapheme_indices(true)
                .map(|(index, value)| index + value.len())
                .find(|index| *index > active.index)
                .map(|index| Cursor::new(active.line, index))
                .or_else(|| {
                    source
                        .lines
                        .get(active.line + 1)
                        .map(|_| Cursor::new(active.line + 1, 0))
                })
                .unwrap_or(active),
            Motion::PreviousWord
            | Motion::LeftWord
            | Motion::Home
            | Motion::SoftHome
            | Motion::ParagraphStart => Cursor::new(active.line, 0),
            Motion::NextWord | Motion::RightWord | Motion::End | Motion::ParagraphEnd => {
                line_end(active.line)?
            }
            Motion::BufferStart => Cursor::default(),
            Motion::BufferEnd => line_end(source.lines.len().checked_sub(1)?)?,
            _ => {
                let projected = self.project(source, active)?;
                let (cursor, preferred) = flow.motion(
                    fonts,
                    &mut self.buffer.as_ref()?.borrow_mut(),
                    projected,
                    preferred,
                    motion,
                )?;
                return Some((self.source_cursor(source, cursor)?, preferred));
            }
        };
        Some((cursor, super::flow::CaretColumn::None))
    }
}
impl Text {
    pub(super) fn ensure_obscuring(&mut self) -> Rc<RefCell<Obscuring>> {
        self.obscuring
            .get_or_insert_with(|| Rc::new(RefCell::new(Obscuring::default())))
            .clone()
    }
    /// Paint and measure password bullets while retaining the real editable source.
    /// Copy/selected-text extraction is unavailable while obscured. Glyph hit testing, selection
    /// and caret geometry use the mask, with UTF-8-safe mapping back to the source. This is a
    /// presentation/privacy policy, not encrypted storage; application editing handles retain data.
    /// The optional display buffer is allocated only while obscured and rebuilt on content/style
    /// changes, never on cursor movement. Existing handles and selections survive live toggles.
    pub fn obscured<'a>(&mut self, value: impl Into<VarCellArg<'a, bool>>) -> &mut Self {
        let obscuring = self.ensure_obscuring();
        super::handle_cell_arg(
            self.id,
            &mut obscuring.borrow_mut().enabled,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::TEXT_DIRTY,
            value,
        );
        self.document.isolate();
        self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        if let Some(selection) = &self.selection {
            selection.handle.refresh_availability();
        }
        self
    }
    pub(super) fn display_buffer(&self) -> Rc<RefCell<Buffer>> {
        if let Some(obscuring) = &self.obscuring {
            let mut obscuring = obscuring.borrow_mut();
            if obscuring.enabled.get() {
                // A model write can precede preparation. An empty display is safe until the
                // mask is prepared; falling back to the original glyph buffer is not.
                return obscuring
                    .buffer
                    .get_or_insert_with(|| {
                        Rc::new(RefCell::new(Buffer::new_empty(
                            self.buffer.borrow().metrics(),
                        )))
                    })
                    .clone();
            }
        }
        self.buffer.clone()
    }
    pub(super) fn display_range(&self, range: TextSelection) -> Option<TextSelection> {
        self.obscuring.as_ref().map_or(Some(range), |obscuring| {
            obscuring.borrow().range(&self.buffer.borrow(), range)
        })
    }
    pub(super) fn source_marker(&self) -> Option<super::TextLineClampMarker> {
        let mut marker = self.flow.borrow().clamp.info()?;
        if let Some(obscuring) = &self.obscuring {
            marker.cursor = obscuring
                .borrow()
                .source_cursor(&self.buffer.borrow(), marker.cursor)?;
        }
        Some(marker)
    }
}
