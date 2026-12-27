use crate::build::{Recording, RecordingResultExt, RecordingStop};
use std::{
    cell::{Cell, Ref, RefCell, RefMut},
    rc::Rc,
};

use cosmic_text::{Attrs, Buffer};

use crate::{
    build::SceneInfo,
    core::{RenderCtx, id::ElementId},
    elements::{
        base::ElementBase,
        build::{BuildContext, Widget},
        scene_cache::CachedScene,
    },
    hit_test::result::HitTestEntry,
    input::{CursorIcon, ElementState, Key, NamedKey},
    interaction::{flags::Interaction, mouse_handler::MouseButton, spatial_index::ClipRegion},
    layout::{layout::StyleExt, layout_style::Style, measure::TextMeasureContext},
    rendering::backend::kurbo::{Affine, Point, Rect as KurboRect},
    scene::scene_ctx::SceneCtx,
    text::{
        Family, FontFeatures, TextAlign, TextEllipsize, TextSpanPaints, TextStretch, TextUnderline,
        TextWeight,
    },
    text_sys::{overflow::TextOverflow, wrap::TextWrap},
    utils::{
        brush::{Brush, sync_image_brush, to_tileink_brush},
        color::Color,
        flags::flag::Flag,
        scene::update_scene,
        state::{handle_arg, handle_cell_arg},
    },
    var::{VarArg, VarCellArg, Variable, VariableCell},
};

mod clamp;
pub use clamp::TextLineClampMarker;
mod content;
use content::{TextContentAuthority, TextSource, buffer_text};
mod editing;
mod geometry;
pub use geometry::TextRangeGeometry;
use geometry::sync_buffer_size_to_bounds;
#[cfg(test)]
mod geometry_tests;
mod inheritance;
mod inline;
mod metrics;
mod paint;
mod selection;

pub use editing::TextEditHandle;

pub use selection::{
    TextSelection, TextSelectionCommands, TextSelectionHandle, TextWordSelectionRule,
};

#[derive(Clone)]
pub(crate) struct TextAttr {
    pub(crate) font_size: VariableCell<f32>,
    pub(crate) line_height: VariableCell<f32>,
    pub(crate) normal_line_height: bool,
    pub(crate) family: Family,
    pub(crate) weight: VariableCell<TextWeight>,
    pub(crate) stretch: TextStretch,
    pub(crate) letter_spacing: VariableCell<f32>,
    pub(crate) font_features: FontFeatures,
    pub(crate) align: Option<TextAlign>,
    pub(crate) wrap: TextWrap,
    pub(crate) overflow: TextOverflow,
    pub(crate) ellipsize: VariableCell<TextEllipsize>,
    pub(crate) color: Variable<Brush>,
    underline: VariableCell<Option<TextUnderline>>,
    devtools_style: Option<Box<DevtoolsTextStyleOverrides>>,
}

#[derive(Clone, Default)]
struct DevtoolsTextStyleOverrides {
    font_size: Option<f32>,
    line_height: Option<f32>,
    letter_spacing: Option<f32>,
}

impl Default for TextAttr {
    fn default() -> Self {
        Self {
            font_size: 16.0.into(),
            line_height: 24.0.into(),
            normal_line_height: false,
            family: Family::SansSerif, // replaced in Text::build from BuildContext::default_font
            weight: TextWeight::NORMAL.into(),
            stretch: TextStretch::default(),
            letter_spacing: 0.0.into(),
            font_features: FontFeatures::new(),
            align: None,
            wrap: TextWrap::Word,
            overflow: TextOverflow::Visible,
            ellipsize: TextEllipsize::None.into(),
            color: Brush::Solid(Color::WHITE).into(),
            underline: None.into(),
            devtools_style: None,
        }
    }
}

impl TextAttr {
    fn effective_font_size(&self) -> f32 {
        if let Some(value) = self
            .devtools_style
            .as_deref()
            .and_then(|style| style.font_size)
        {
            return value;
        }
        self.font_size.get()
    }

    fn effective_line_height(&self) -> f32 {
        if let Some(value) = self
            .devtools_style
            .as_deref()
            .and_then(|style| style.line_height)
        {
            return value;
        }
        self.line_height.get()
    }

    fn effective_letter_spacing(&self) -> f32 {
        if let Some(value) = self
            .devtools_style
            .as_deref()
            .and_then(|style| style.letter_spacing)
        {
            return value;
        }
        self.letter_spacing.get()
    }

    fn cosmic_attrs(&self) -> Attrs<'static> {
        Attrs::new()
            .family(self.family.to_cosmic())
            .weight(self.weight.get().to_cosmic())
            .stretch(self.stretch.to_cosmic())
            .letter_spacing(self.effective_letter_spacing())
            .font_features(self.font_features.to_cosmic())
    }
}

struct TextSelectionState {
    handle: TextSelectionHandle,
    commands: TextSelectionCommands,
    painting: selection::SelectionPaint,
    events_installed: bool,
}

impl TextSelectionState {
    fn new(buffer: Rc<RefCell<Buffer>>, redraw_signal: Rc<Cell<bool>>) -> Self {
        let handle = TextSelectionHandle::new(buffer, redraw_signal);
        let commands = TextSelectionCommands::new(&handle);
        let painting = selection::SelectionPaint::new(&handle);
        Self {
            handle,
            commands,
            painting,
            events_installed: false,
        }
    }
}

/// Styled text content.
#[derive(macros::WidgetTrace)]
pub struct Text {
    id: ElementId,
    style: Style,
    pub(crate) buffer: Rc<RefCell<Buffer>>,
    cached_scene: CachedScene,
    content_box: KurboRect,
    line_clamp: clamp::LineClamp,
    // Root-cause fix: BUFFER_EDITED is a one-frame invalidation, while content ownership must
    // persist across later size and style rebuilds until the bound property actually changes.
    content_authority: Rc<Cell<TextContentAuthority>>,
    selection: Option<TextSelectionState>,

    pub(crate) props: TextProps,
    inheritance: inheritance::Inheritance,
}

impl Text {
    const COLOR_DIRTY: Flag = Flag::new(3);
    const TEXT_DIRTY: Flag = Flag::new(4);
    const BUFFER_EDITED: Flag = Flag::new(5);
    const PAINT_DIRTY: Flag = Flag::new(6);
    const CONTENT_DIRTY: Flag = Flag::new(7);
    const INHERITED_DIRTY: Flag = Flag::new(8);
    const ELLIPSIZE_DIRTY: Flag = Flag::new(9);

    pub fn get_size(&self) -> (f32, f32) {
        self.props.base.get_size()
    }
    pub fn get_font_size(&self) -> f32 {
        self.props.attr.effective_font_size()
    }
    pub fn measure_text_size(
        &self,
        text: &str,
        font_system: &mut cosmic_text::FontSystem,
    ) -> (f32, f32) {
        let mut buffer = self.buffer.borrow().clone();
        buffer.set_text(
            text,
            &self.props.attr.cosmic_attrs(),
            cosmic_text::Shaping::Advanced,
            self.props.attr.align.map(|align| align.to_cosmic()),
        );
        buffer.set_metrics(cosmic_text::Metrics::new(
            self.props.attr.effective_font_size(),
            self.props.attr.effective_line_height(),
        ));
        buffer.set_wrap(cosmic_text::Wrap::None);
        buffer.set_size(None, None);
        buffer.shape_until_scroll(font_system, false);
        let size = crate::layout::measure::shaped_text_size(&buffer, None);
        (size.width, size.height)
    }
    /// Window-space line boxes for a source cursor range in the prepared glyph layout.
    /// Returns None for hidden text, invalid UTF-8 cursors or pending local content/layout changes.
    /// Rectangles are logical selection boxes, before ancestor/content clipping; they are
    /// not glyph ink bounds. This does not shape text, allocate selection state, or change
    /// the user's active selection. Reversed ranges are accepted; collapsed ranges are empty.
    pub fn range_rects(&self, range: TextSelection) -> Option<Vec<(f32, f32, f32, f32)>> {
        Some(self.range_geometry(range)?.into_window_rects())
    }
    /// Exact source fragments and their complete affine, before clipping. Unlike window-space
    /// bounding boxes this snapshot supports precise inline hits and owner-projected surfaces.
    /// Readiness, UTF-8 validation and selection preservation match `range_rects`.
    pub fn range_geometry(&self, range: TextSelection) -> Option<TextRangeGeometry> {
        if !self.prepared_geometry_is_ready() {
            return None;
        }
        let transform = self.content_transform();
        self.inverse_content_transform()?;
        Some(TextRangeGeometry {
            transform,
            rects: selection::range_rects(
                &self.buffer.borrow(),
                range,
                crate::rendering::backend::kurbo::Affine::IDENTITY,
            )?,
        })
    }
    /// Prepared virtual marker in logical window coordinates. The cursor addresses unchanged
    /// source text at its visual cutoff. None also covers pending local layout/content changes.
    pub fn line_clamp_marker(&self) -> Option<TextLineClampMarker> {
        if !self.prepared_geometry_is_ready() {
            return None;
        }
        let mut marker = self.line_clamp.info()?;
        let transform = self.content_transform();
        self.inverse_content_transform()?;
        marker.bounds = geometry::transform_rect(transform, marker.bounds);
        Some(marker)
    }
    fn prepared_geometry_is_ready(&self) -> bool {
        // Paint-only changes must not retire prepared geometry or reshape source on hover.
        !(self.props.base.is_dirty(
            Self::CONTENT_DIRTY | Self::TEXT_DIRTY | Self::BUFFER_EDITED | Self::ELLIPSIZE_DIRTY,
        ) || self.props.base.is_common_dirty(Self::LAYOUT_DIRTY)
            || !self.is_visible())
    }
    pub fn get_buffer(&self) -> Ref<'_, Buffer> {
        self.buffer.borrow()
    }
    pub fn get_buffer_mut(&mut self) -> RefMut<'_, Buffer> {
        self.buffer.borrow_mut()
    }
    pub fn get_global_pos(&self) -> (f32, f32) {
        self.props.base.get_global_pos()
    }
}

impl Text {
    /// Apply a local affine after layout translation, without changing prepared text or metrics.
    /// Glyph paint, selection, caret, inline geometry and pointer hits share this transform.
    pub fn translate<'a>(&mut self, transform: impl Into<VarCellArg<'a, Affine>>) -> &mut Self {
        self.props
            .base
            .set_transform(self.id(), Self::POSITION_DIRTY, transform);
        self
    }
    pub fn get_line_height(&self) -> f32 {
        self.props.attr.effective_line_height()
    }
    /// Font size.
    pub fn font_size<'a>(&mut self, font_size: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        self.inheritance.declared |= inheritance::SIZE;
        handle_cell_arg(
            self.id(),
            &mut self.props.attr.font_size,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Text::TEXT_DIRTY,
            font_size,
        );
        self.props.base.add_common_dirty(Text::LAYOUT_DIRTY);
        self
    }
    /// Line height in pixels.
    pub fn line_height<'a>(&mut self, line_height: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        if self.props.attr.normal_line_height {
            self.props.attr.normal_line_height = false;
            self.props.base.add_dirty(Self::TEXT_DIRTY);
        }
        self.inheritance.declared |= inheritance::HEIGHT;
        handle_cell_arg(
            self.id(),
            &mut self.props.attr.line_height,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Text::TEXT_DIRTY,
            line_height,
        );
        self.props.base.add_common_dirty(Text::LAYOUT_DIRTY);
        self
    }
    pub fn family(&mut self, family: Family) -> &mut Self {
        self.inheritance.declared |= inheritance::FAMILY;
        self.props.attr.family = family;
        self.props.base.add_dirty(Text::TEXT_DIRTY);
        self.props.base.add_common_dirty(Text::LAYOUT_DIRTY);
        self
    }
    /// Static OpenType shaping features such as tabular numerals.
    pub fn font_features(&mut self, features: FontFeatures) -> &mut Self {
        self.inheritance.declared |= inheritance::FEATURES;
        if self.props.attr.font_features != features {
            self.props.attr.font_features = features;
            self.props.base.add_dirty(Text::TEXT_DIRTY);
            self.props.base.add_common_dirty(Text::LAYOUT_DIRTY);
        }
        self
    }
    /// Underline decoration changes paint only; it does not reshape text or reserve line space.
    pub fn underline<'a>(
        &mut self,
        underline: impl Into<VarCellArg<'a, Option<TextUnderline>>>,
    ) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.attr.underline,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Text::PAINT_DIRTY,
            underline,
        );
        self
    }
    /// Per-metadata interaction colors and underlines. Replaces one paint-only binding;
    /// source text, typography, shaping, line clamp and range geometry remain unchanged.
    pub fn span_paints<'a>(&mut self, paints: impl Into<VarArg<'a, TextSpanPaints>>) -> &mut Self {
        handle_arg(
            self.id(),
            &mut self.props.span_paints,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::PAINT_DIRTY,
            paints,
        );
        self
    }
    /// Text color or theme token.
    pub fn color<'a>(&mut self, brush: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        self.inheritance.declared |= inheritance::COLOR;
        handle_arg(
            self.id(),
            &mut self.props.attr.color,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Text::COLOR_DIRTY,
            brush,
        );
        self
    }
    /// Set letter spacing (tracking) in EM
    pub fn letter_spacing<'a>(
        &mut self,
        letter_spacing: impl Into<VarCellArg<'a, f32>>,
    ) -> &mut Self {
        self.inheritance.declared |= inheritance::TRACKING;
        handle_cell_arg(
            self.id(),
            &mut self.props.attr.letter_spacing,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Text::TEXT_DIRTY,
            letter_spacing,
        );
        self.props.base.add_common_dirty(Text::LAYOUT_DIRTY);
        self
    }
    pub fn weight<'a>(&mut self, weight: impl Into<VarCellArg<'a, TextWeight>>) -> &mut Self {
        self.inheritance.declared |= inheritance::WEIGHT;
        handle_cell_arg(
            self.id(),
            &mut self.props.attr.weight,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Text::TEXT_DIRTY,
            weight,
        );
        self.props.base.add_common_dirty(Text::LAYOUT_DIRTY);
        self
    }
    /// Horizontal text alignment.
    pub fn align(&mut self, align: TextAlign) -> &mut Self {
        self.inheritance.declared |= inheritance::ALIGN;
        self.props.attr.align = Some(align);
        self.props.base.add_dirty(Text::TEXT_DIRTY);
        self.props.base.add_common_dirty(Text::LAYOUT_DIRTY);
        self
    }
    pub fn mark_edited(&mut self) {
        // A buffer edit is the new content authority. Retiring an older property-content dirty
        // bit prevents first-layout setup (notably Input's initial value) from replacing that
        // buffer with the stale property value. A later reactive property write sets the bit
        // again and intentionally takes authority back.
        self.props.base.remove_dirty(Text::CONTENT_DIRTY);
        self.content_authority.set(TextContentAuthority::Buffer);
        self.props.base.add_dirty(Text::BUFFER_EDITED);
        if let Some(selection) = &self.selection {
            selection.handle.reset_pointer_sequence();
            selection.handle.reconcile_with_buffer();
        }
    }
    pub fn wrap(&mut self, wrap: TextWrap) {
        self.inheritance.declared |= inheritance::WRAP;
        self.props.attr.wrap = wrap;
        self.props.base.add_dirty(Text::TEXT_DIRTY);
        self.props.base.add_common_dirty(Text::LAYOUT_DIRTY);
    }
    /// Choose paragraph-local end ellipsis or a global block line-clamp projection.
    /// The source buffer and explicit accessible name are unchanged; copying retains the source.
    pub fn ellipsize<'a>(&mut self, value: impl Into<VarCellArg<'a, TextEllipsize>>) -> &mut Self {
        self.inheritance.declared |= inheritance::ELLIPSIZE;
        handle_cell_arg(
            self.id(),
            &mut self.props.attr.ellipsize,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::ELLIPSIZE_DIRTY,
            value,
        );
        self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        self
    }
    pub fn overflow(&mut self, overflow: TextOverflow) -> &mut Self {
        if self.props.attr.overflow != overflow {
            self.props.attr.overflow = overflow;
            self.props.base.add_dirty(Text::PAINT_DIRTY);
        }
        self
    }
    pub fn editable(&mut self, editable: bool) {
        if editable {
            self.props.base.add_interaction(Interaction::EDITABLE);
        } else {
            self.props.base.remove_interaction(Interaction::EDITABLE);
        }
    }

    fn ensure_selection(&mut self) -> &mut TextSelectionState {
        let transform = self.content_transform();
        let inverse = self.inverse_content_transform();
        let marker = self.line_clamp.info();
        let state = self.selection.get_or_insert_with(|| {
            TextSelectionState::new(Rc::clone(&self.buffer), self.props.base.get_redraw_signal())
        });
        // Existing and late-created handles both follow the latest prepared content matrix.
        state.handle.set_presentation(transform, inverse);
        state.handle.set_line_clamp_marker(marker);
        state
    }

    /// Install native pointer selection, focus, and Copy/Select All commands for this text.
    ///
    /// A double press selects the Unicode word-bound segment under the pointer and a triple press
    /// selects its logical line. `edit.select_all` remains the explicit full-buffer operation.
    ///
    /// Calling this more than once is a no-op. Editable controls can instead use
    /// [`Self::selection_handle`] and route their own input surface into the same selection model.
    pub fn selectable<'a>(
        &'a mut self,
        ctx: &mut BuildContext<'_>,
    ) -> crate::errors::Result<&'a mut Self> {
        let selection_state = self.ensure_selection();
        if selection_state.events_installed {
            return Ok(self);
        }
        let selection = selection_state.handle.clone();
        let commands = selection_state.commands.clone();
        commands.register(self, ctx)?;
        self.cursor_icon(CursorIcon::Text);

        let focused_selection = selection.clone();
        self.on_focused(ctx, move |_| {
            focused_selection.set_visible(true);
            Ok(())
        });
        let blurred_selection = selection.clone();
        self.on_blurred(ctx, move |_| {
            blurred_selection.set_visible(false);
            blurred_selection.reset_pointer_sequence();
            Ok(())
        });

        let pressed_selection = selection.clone();
        self.on_mouse_down(ctx, MouseButton::Left, move |event_ctx| {
            pressed_selection.pointer_pressed(event_ctx.event.x, event_ctx.event.y)?;
            event_ctx.request_redraw();
            Ok(())
        });

        let drag_started_selection = selection.clone();
        self.on_drag_started(ctx, move |event_ctx| {
            drag_started_selection.pointer_drag_started(
                event_ctx.event.start_x,
                event_ctx.event.start_y,
                event_ctx.event.x,
                event_ctx.event.y,
            );
            event_ctx.request_redraw();
            Ok(())
        });
        let drag_selection = selection.clone();
        self.on_drag(ctx, move |event_ctx| {
            drag_selection.extend_to(event_ctx.event.x, event_ctx.event.y);
            event_ctx.request_redraw();
            Ok(())
        });

        self.on_keyboard_input(ctx, move |event_ctx, _| {
            if event_ctx.event.state == ElementState::Pressed {
                selection.reset_pointer_sequence();
                if !event_ctx.event.repeat
                    && event_ctx.event.logical_key == Key::Named(NamedKey::Copy)
                {
                    selection.copy_to_clipboard()?;
                    event_ctx.request_redraw();
                }
            }
            Ok(())
        });

        self.selection
            .as_mut()
            .expect("selection was initialized before event registration")
            .events_installed = true;
        Ok(self)
    }

    /// Return the shared selection model owned and painted by this text.
    pub fn selection_handle(&mut self) -> TextSelectionHandle {
        self.ensure_selection().handle.clone()
    }

    /// Share the existing shaped buffer and selection with an external editable control.
    /// Edits invalidate layout only when content changes; cursor movement is paint-only.
    /// Creating the handle materializes a pending property value before its first edit.
    pub fn editing_handle(&mut self) -> TextEditHandle {
        if self.props.base.is_dirty(Self::CONTENT_DIRTY) {
            self.materialize_property_content();
        }
        let selection = self.selection_handle();
        TextEditHandle::new(self, selection)
    }

    /// Add characters that subdivide the default Unicode double-press selection.
    ///
    /// This follows editor-style `wordSeparators`: pressing a separator selects that character,
    /// while pressing adjacent content selects only the portion between separators.
    pub fn additional_word_separators(&mut self, separators: impl AsRef<str>) -> &mut Self {
        self.ensure_selection()
            .handle
            .add_word_separators(separators);
        self
    }

    /// Remove every additional word separator.
    pub fn clear_additional_word_separators(&mut self) -> &mut Self {
        self.ensure_selection().handle.clear_word_separators();
        self
    }

    /// Completely override the word range selected by a double press.
    ///
    /// Call [`Self::use_default_word_selection_rule`] to restore Unicode selection and any
    /// configured additional separators.
    pub fn word_selection_rule(&mut self, rule: impl TextWordSelectionRule + 'static) -> &mut Self {
        self.ensure_selection().handle.set_word_selection_rule(rule);
        self
    }

    /// Restore Unicode double-press selection and any configured additional separators.
    pub fn use_default_word_selection_rule(&mut self) -> &mut Self {
        self.ensure_selection().handle.clear_word_selection_rule();
        self
    }

    /// Commands registered when [`Self::selectable`] is installed, if selection was enabled.
    pub fn selection_commands(&self) -> Option<&TextSelectionCommands> {
        self.selection.as_ref().map(|selection| &selection.commands)
    }

    /// Selection highlight color.
    pub fn selection_color(&mut self, brush: impl Into<Brush>) -> &mut Self {
        self.ensure_selection()
            .handle
            .color_state()
            .set(brush.into());
        self.props.base.request_redraw();
        self
    }

    /// Return the selected text, if the range is nonempty and valid.
    pub fn selected_text(&self) -> Option<String> {
        self.selection
            .as_ref()
            .and_then(|selection| selection.handle.selected_text())
    }
}

fn cached_text_scene_depends_on_size(attr: &TextAttr, buffer: &Buffer) -> bool {
    buffer.lines.len() != 1
        || !matches!(attr.wrap, TextWrap::None)
        // Default alignment follows the actual prepared paragraph base direction.
        // Read the prepared paragraph instead of assuming that an omitted alignment means left.
        || !(attr.align == Some(TextAlign::Left)
            || attr.align.is_none()
                && !buffer.layout_runs().next().is_some_and(|run|run.rtl))
        || attr.overflow == TextOverflow::Clip
        || attr.ellipsize.get() != TextEllipsize::None
        || !matches!(*attr.color.get(), Brush::Solid(_))
}

#[derive(Clone)]
pub(crate) struct TextProps {
    content: TextSource,
    span_paints: Variable<TextSpanPaints>,
    pub(crate) base: ElementBase,
    attr: TextAttr,
}

impl Default for TextProps {
    fn default() -> Self {
        let mut base = ElementBase::default();
        base.add_common_dirty(Text::UNINITIALIZED);
        Self {
            content: TextSource::default(),
            span_paints: TextSpanPaints::default().into(),
            base,
            attr: TextAttr::default(),
        }
    }
}

impl StyleExt for Text {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for Text {
    fn root(&self) -> &impl Widget {
        self
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        self
    }
    fn id(&self) -> ElementId {
        self.id
    }
    fn get_base(&self) -> &ElementBase {
        &self.props.base
    }
    fn get_base_mut(&mut self) -> &mut ElementBase {
        &mut self.props.base
    }
    fn devtools_style_snapshot(&self) -> crate::devtools::DevtoolsStyleSnapshot {
        use crate::devtools::DevtoolsStyleProperty;

        let mut snapshot = crate::devtools::DevtoolsStyleSnapshot::default();
        snapshot.set(
            DevtoolsStyleProperty::TextFontSize,
            self.props.attr.effective_font_size(),
        );
        snapshot.set(
            DevtoolsStyleProperty::TextLineHeight,
            self.props.attr.effective_line_height(),
        );
        snapshot.set(
            DevtoolsStyleProperty::TextLetterSpacing,
            self.props.attr.effective_letter_spacing(),
        );
        snapshot
    }
    fn set_devtools_style_override(
        &mut self,
        property: crate::devtools::DevtoolsStyleProperty,
        value: f32,
    ) -> Result<(), crate::devtools::DevtoolsOverrideError> {
        use crate::devtools::{DevtoolsOverrideError, DevtoolsStyleProperty};

        if !property.accepts_value(value) {
            return Err(DevtoolsOverrideError::InvalidValue);
        }
        let style = &mut self.props.attr.devtools_style;
        let slot = match property {
            DevtoolsStyleProperty::TextFontSize => {
                &mut style.get_or_insert_with(Default::default).font_size
            }
            DevtoolsStyleProperty::TextLineHeight => {
                &mut style.get_or_insert_with(Default::default).line_height
            }
            DevtoolsStyleProperty::TextLetterSpacing => {
                &mut style.get_or_insert_with(Default::default).letter_spacing
            }
            _ => return Err(DevtoolsOverrideError::UnsupportedProperty),
        };
        if *slot != Some(value) {
            *slot = Some(value);
            self.props.base.add_dirty(Self::TEXT_DIRTY);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        Ok(())
    }
    fn clear_devtools_style_overrides(&mut self) {
        let Some(mut style) = self.props.attr.devtools_style.take() else {
            return;
        };
        let changed = style.font_size.take().is_some()
            | style.line_height.take().is_some()
            | style.letter_spacing.take().is_some();
        if changed {
            self.props.base.add_dirty(Self::TEXT_DIRTY);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
    }
    fn build(build_context: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        build_context.construct(|build_context| {
            let style = Style::default();
            let id = build_context.tree.new_leaf(style.clone())?;
            let mut props = TextProps::default();
            props.attr.family = build_context.default_font;
            props
                .base
                .set_redraw_signal(Rc::clone(build_context.redraw_signal));
            props.base.add_common_dirty(Text::UNINITIALIZED);
            props.base.pixel_snap =
                super::pixel_snap::PixelSnapPolicy::Static(build_context.scene.pixel_align);
            props.base.add_dirty(Text::TEXT_DIRTY);
            props.base.add_dirty(Text::CONTENT_DIRTY);
            let metrics = cosmic_text::Metrics::new(
                props.attr.effective_font_size(),
                props.attr.effective_line_height(),
            );
            let mut buffer = Buffer::new(build_context.font_system, metrics);
            props.content.apply(&mut buffer, &props.attr);
            let buffer = Rc::new(RefCell::new(buffer));
            let text_edit = Text {
                id,
                style,
                buffer,
                cached_scene: CachedScene::new(build_context.scale_factor),
                content_box: KurboRect::ZERO,
                line_clamp: clamp::LineClamp::default(),
                content_authority: Rc::new(Cell::new(TextContentAuthority::Property)),
                selection: None,
                inheritance: inheritance::Inheritance::new(build_context),
                props,
            };

            Ok(Box::new(text_edit))
        })
    }

    fn before_compute_layout(
        &mut self,
        build_context: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.resolve_inherited_style(build_context)?;
        self.resolve_normal_line_height(build_context.font_system)?;
        self.parent_visible(parent_visible);
        let layout_inputs =
            Text::CONTENT_DIRTY | Text::TEXT_DIRTY | Text::BUFFER_EDITED | Text::ELLIPSIZE_DIRTY;
        if self.props.base.is_dirty(layout_inputs) {
            self.line_clamp.invalidate();
            if self.props.base.is_dirty(Text::CONTENT_DIRTY) {
                self.materialize_property_content();
            } else if self.props.base.is_dirty(Text::TEXT_DIRTY) {
                self.rebuild_style_content();
            }
            // Ellipsizing changes shaped layout only. Keep the original text and rich spans.
            self.buffer
                .borrow_mut()
                .set_ellipsize(self.props.attr.ellipsize.get().to_cosmic());
            build_context.tree.set_node_context(
                self.id,
                TextMeasureContext {
                    buffer: self.buffer.clone(),
                    line_limit: self.props.attr.ellipsize.get().line_limit(),
                },
            )?;
            // Root-cause fix: hidden/zero-area text may not paint for many frames. Consume
            // prepared inputs now so they cannot repeatedly reset shaping and layout caches;
            // keep the scene invalid until a visible, non-empty paint actually rebuilds it.
            self.props.base.remove_dirty(layout_inputs);
            self.props.base.add_dirty(Text::PAINT_DIRTY);
        }
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            build_context
                .tree
                .set_widget_style(self.id(), &self.style)?;
            self.props.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        Ok(self.is_visible())
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        let info = update_scene(ctx, self)?;
        if self.is_visible() {
            self.sync_content_geometry(ctx.tree.layout(self.id())?);
            if self.props.base.is_common_dirty(Self::SIZE_DIRTY)
                || self.props.base.is_dirty(Self::PAINT_DIRTY)
            {
                // Intrinsic measurement can use an unconstrained width. Final alignment and bidi
                // fragments must use the content box before semantic/range consumers or paint.
                // The buffer reuses prepared lines when its size and shaping inputs are unchanged.
                sync_buffer_size_to_bounds(self);
                self.buffer
                    .borrow_mut()
                    .shape_until_scroll(ctx.font_system, false);
            }
            self.line_clamp.prepare(
                ctx.font_system,
                &self.buffer.borrow(),
                &self.props.attr,
                self.content_box.width() as f32,
            );
        }
        self.sync_selection_presentation();
        if let Some(selection) = &self.selection {
            selection
                .handle
                .set_line_clamp_marker(self.line_clamp.info());
        }
        Ok(info)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY)
            || self
                .props
                .base
                .is_dirty(Self::INHERITED_DIRTY | Self::ELLIPSIZE_DIRTY)
            || self.inheritance.registry_changed()
        {
            return Recording::Break(RecordingStop::Retry(
                crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                    widget: "Text",
                    id: self.id(),
                },
            ));
        }
        if !self.is_visible()
            || !self
                .get_base()
                .has_presentation_area(self.id())
                .recording()?
        {
            return Recording::Continue(());
        }
        if ctx.renderer_resources_are_fresh()
            || self.props.base.is_common_dirty(Self::UNINITIALIZED)
            || self.props.base.is_dirty(Self::COLOR_DIRTY)
        {
            sync_image_brush(ctx.renderer, &self.props.attr.color.get()).recording()?;
        }
        let width = self.props.base.width.max(0.0).round() as u32;
        let height = self.props.base.height.max(0.0).round() as u32;

        if width == 0 || height == 0 {
            return Recording::Continue(());
        }

        let overflow = if matches!(self.props.attr.ellipsize.get(), TextEllipsize::End(_)) {
            TextOverflow::Clip
        } else {
            self.props.attr.overflow
        };
        let size_dirty = self.props.base.is_common_dirty(Text::SIZE_DIRTY);
        let cached_scene_size_dependent = size_dirty
            && cached_text_scene_depends_on_size(&self.props.attr, &self.buffer.borrow());
        let needs_rebuild = !self
            .cached_scene
            .is_ready_for(ctx.target_canvas.scale_factor())
            || self.props.base.is_common_dirty(Text::UNINITIALIZED)
            || cached_scene_size_dependent
            || self.props.base.is_dirty(
                Text::TEXT_DIRTY
                    | Text::BUFFER_EDITED
                    | Text::COLOR_DIRTY
                    | Text::PAINT_DIRTY
                    | Text::CONTENT_DIRTY,
            );

        if needs_rebuild {
            sync_buffer_size_to_bounds(self);
            let span_paints = self.props.span_paints.get();
            let layout = {
                let mut buffer = self.buffer.borrow_mut();
                if matches!(self.props.content, TextSource::Rich(_))
                    || self.content_authority.get() == TextContentAuthority::Buffer
                    || self.line_clamp.info().is_some()
                    || !span_paints.entries().is_empty()
                {
                    // The uniform layout has one brush and discards span paint identities.
                    // Reuse prepared glyphs instead of flattening colors or reshaping each span.
                    buffer.shape_until_scroll(ctx.font_system, false);
                    paint::PreparedText::Runs(ctx.text_context.layout_buffer_runs_filtered(
                        ctx.font_system,
                        &buffer,
                        |line, glyph| self.line_clamp.includes(line, glyph),
                    ))
                } else {
                    paint::PreparedText::Uniform(
                        ctx.text_context.layout_buffer(ctx.font_system, &mut buffer),
                    )
                }
            };
            let text_brush = self.props.attr.color.get();
            let text_brush = to_tileink_brush(
                &text_brush,
                0.,
                0.,
                self.content_box.width() as f32,
                self.content_box.height() as f32,
            )
            .recording()?;
            let marker = self.line_clamp.paint(ctx.font_system, ctx.text_context);
            let mut underlines = match self.props.attr.underline.get() {
                Some(underline) => crate::text_sys::decoration::underline_rects(
                    &self.buffer.borrow(),
                    underline,
                    |line, glyph| self.line_clamp.includes(line, glyph),
                )
                .recording()?,
                None => Vec::new(),
            };
            if let Some(underline) = self.props.attr.underline.get()
                && let Some(rect) = self.line_clamp.underline(underline)
            {
                underlines.push(rect);
            }
            let span_underlines = crate::text_sys::decoration::span_underline_rects(
                &self.buffer.borrow(),
                &span_paints,
                |line, glyph| self.line_clamp.includes(line, glyph),
            )
            .recording()?;
            let content_box = KurboRect::from_origin_size(Point::ORIGIN, self.content_box.size());
            self.cached_scene
                .rebuild(
                    width as f32,
                    height as f32,
                    ctx.target_canvas.scale_factor(),
                    |scene| {
                        layout.record(
                            scene,
                            &text_brush,
                            (overflow == TextOverflow::Clip).then_some(content_box),
                            marker.as_ref(),
                            &span_paints,
                        );
                        paint::span_underlines(
                            scene,
                            &span_underlines,
                            &text_brush,
                            (overflow == TextOverflow::Clip).then_some(content_box),
                        );
                        for &rect in &underlines {
                            paint::underline(
                                scene,
                                rect,
                                &text_brush,
                                (overflow == TextOverflow::Clip).then_some(content_box),
                            );
                        }
                    },
                )
                .recording()?;
            self.props
                .base
                .remove_common_dirty(Text::UNINITIALIZED | Text::SIZE_DIRTY);
            self.props.base.remove_dirty(
                Text::TEXT_DIRTY
                    | Text::BUFFER_EDITED
                    | Text::COLOR_DIRTY
                    | Text::PAINT_DIRTY
                    | Text::CONTENT_DIRTY,
            );
        } else if size_dirty {
            // Root-cause optimization: exactly one left-aligned, unwrapped, visible solid-color
            // glyph run has no size-dependent draw data. Explicit line breaks remain dependent on
            // height because Cosmic Text filters layout runs to the current buffer bounds.
            sync_buffer_size_to_bounds(self);
            self.buffer
                .borrow_mut()
                .shape_until_scroll(ctx.font_system, false);
            self.props.base.remove_common_dirty(Text::SIZE_DIRTY);
        }

        let paint = self
            .props
            .base
            .paint_transform_from_origin_in_scope(self.id(), self.content_box.origin(), ctx)
            .recording()?;
        let content_transform = self.content_transform();
        let content_inverse = self.inverse_content_transform();
        let content_bounds = KurboRect::from_origin_size(Point::ORIGIN, self.content_box.size());
        let id = self.id();
        if let Some(selection) = &mut self.selection {
            selection
                .handle
                .set_presentation(content_transform, content_inverse);
            selection
                .painting
                .record(&selection.handle, ctx, id, content_bounds, paint, overflow)
                .recording()?;
        }
        self.cached_scene
            .prepared(ctx.target_canvas.scale_factor())
            .recording()?
            .append_to_transform(ctx, self.id(), paint)
            .recording()?;
        Recording::Continue(())
    }

    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove(self.id())?;
        Ok(())
    }
    fn drop_events(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_events(self.id())?;
        if let Some(selection) = &mut self.selection {
            selection.events_installed = false;
            selection.handle.reset_pointer_sequence();
            selection.handle.set_visible(false);
        }
        Ok(())
    }
    fn drop_animations(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_animations(self.id())?;
        Ok(())
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.box_hit_test(pos)
    }

    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        if !self.can_target_pointer(result) {
            return Ok(false);
        }
        self.sync_selection_presentation();
        if self.contains_point(pos)? {
            if let Some(clip_region) = clip_region
                && !clip_region.region.contains_point(pos.0, pos.1)
            {
                return Ok(false);
            }
            result.add_for_input(
                HitTestEntry {
                    target: self.id(),
                    position: pos,
                    cursor: self.props.base.get_cursor(),
                },
                self.get_base().is_enabled(),
            );
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use cosmic_text::{Attrs, Buffer, FontSystem, Metrics, Shaping};

    use crate::{
        command::CommandRegistry,
        elements::build::{BuildContext, Widget},
        input::CursorIcon,
        interaction::flags::Interaction,
        layout::LayoutTree,
        motion::binding::manager::MotionManager,
        scene::{event_hooks::EventHooks, scene::Scene},
        testing::with_build_context,
        text::{Family, TextOverflow},
        var::State,
    };

    use super::{
        Text, TextAttr, TextContentAuthority, TextSelection, buffer_text,
        cached_text_scene_depends_on_size,
    };

    #[test]
    fn fractional_shaped_metrics_are_preserved_by_layout_and_explicit_measurement() {
        use crate::{layout::StyleExt, text::TextWrap};
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text("Fractional size".to_owned())
                .font_size(13.3)
                .line_height(19.25)
                .width(taffy::Dimension::fit_content());
            text.wrap(TextWrap::None);
            crate::testing::semantic_snapshot(text.as_mut(), ctx, (300.0, 100.0)).unwrap();
            let shaped = text
                .get_buffer()
                .layout_runs()
                .fold((0.0_f32, 0.0_f32), |(w, h), run| {
                    (w.max(run.line_w), h.max(run.line_top + run.line_height))
                });
            assert!(
                shaped.0.fract().abs() > 0.001,
                "fixture must have a fractional shaped advance"
            );
            assert_eq!(
                text.get_size(),
                shaped,
                "integer raster extents must not inflate intrinsic flex layout"
            );
            assert_eq!(
                text.measure_text_size("Fractional size", ctx.font_system),
                shaped
            );
            let multi = text.measure_text_size("First\nSecond", ctx.font_system);
            assert_eq!(multi.1, 38.5);
        });
    }

    #[test]
    fn underline_tracks_shaped_baselines_without_affecting_measurement() {
        use crate::text::TextUnderline;
        use crate::var::StateCell;
        with_build_context(|ctx| {
            let underline = StateCell::new(None);
            let mut text = Text::build(ctx).unwrap();
            text.text("alpha\nbeta".to_owned())
                .font_size(14.0)
                .line_height(20.0)
                .underline(&underline);
            crate::testing::semantic_snapshot(&mut *text, ctx, (200.0, 100.0)).unwrap();
            let size = text.get_size();
            let decoration = TextUnderline::new(4.0, 1.0).unwrap();
            text.get_base_mut().remove_common_dirty(Text::LAYOUT_DIRTY);
            underline.set(Some(decoration));
            assert!(!text.get_base().is_common_dirty(Text::LAYOUT_DIRTY));
            assert!(text.get_base().is_dirty(Text::PAINT_DIRTY));
            let buffer = text.get_buffer();
            let rects =
                crate::text_sys::decoration::underline_rects(&buffer, decoration, |_, _| true)
                    .unwrap();
            let runs: Vec<_> = tileink::text_layout_runs(&buffer).collect();
            assert_eq!(rects.len(), 2);
            for (rect, run) in rects.iter().zip(runs) {
                assert_eq!(rect.y0, f64::from(run.line_y) + 4.0);
                assert_eq!(rect.height(), 1.0);
                assert!(rect.width() > 0.0);
            }
            assert_eq!(text.get_size(), size);
        });
    }

    #[test]
    fn negative_global_pos_clamps_to_zero() {
        let neg: f32 = -50.0;
        let x = neg.max(0.0) as u32;
        assert_eq!(x, 0, "negative coordinate should clamp to 0, not wrap");

        let window_w: u32 = 800;
        let max_width = window_w.saturating_sub(x);
        assert_eq!(max_width, 800);
    }

    #[test]
    fn text_overflow_is_visible_until_the_caller_opts_into_clipping() {
        assert_eq!(TextAttr::default().overflow, TextOverflow::Visible);
    }

    fn cache_policy_buffer(source: &str) -> Buffer {
        let mut fonts = FontSystem::new();
        let mut buffer = Buffer::new(&mut fonts, Metrics::new(14., 24.));
        buffer.set_text(source, &Attrs::new(), Shaping::Advanced, None);
        buffer.set_wrap(cosmic_text::Wrap::None);
        buffer.set_size(Some(200.), Some(100.));
        buffer.shape_until_scroll(&mut fonts, false);
        buffer
    }

    #[test]
    fn unwrapped_left_aligned_solid_text_reuses_its_scene_across_size_changes() {
        let mut attr = TextAttr {
            wrap: crate::text::TextWrap::None,
            ..TextAttr::default()
        };

        assert!(!cached_text_scene_depends_on_size(
            &attr,
            &cache_policy_buffer("label")
        ));

        attr.align = Some(crate::text::TextAlign::Left);
        assert!(!cached_text_scene_depends_on_size(
            &attr,
            &cache_policy_buffer("label")
        ));
    }

    #[test]
    fn direction_auto_rtl_text_must_rebuild_after_width_changes() {
        let mut fonts = FontSystem::new();
        let mut buffer = Buffer::new(&mut fonts, Metrics::new(14., 24.));
        buffer.set_text(
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
            &Attrs::new(),
            Shaping::Advanced,
            None,
        );
        buffer.set_wrap(cosmic_text::Wrap::None);
        buffer.set_size(Some(200.), Some(24.));
        buffer.shape_until_scroll(&mut fonts, false);
        assert!(buffer.layout_runs().next().unwrap().rtl);
        let attr = TextAttr {
            wrap: crate::text::TextWrap::None,
            ..Default::default()
        };
        assert!(
            cached_text_scene_depends_on_size(&attr, &buffer),
            "automatic RTL aligns to the right and its recorded glyph positions depend on width"
        );
    }

    #[test]
    fn explicit_multiline_text_rebuilds_its_scene_after_a_size_change() {
        let mut font_system = FontSystem::new();
        let mut buffer = Buffer::new(&mut font_system, Metrics::new(12.0, 16.0));
        buffer.set_text("first\nsecond", &Attrs::new(), Shaping::Advanced, None);
        let attr = TextAttr {
            wrap: crate::text::TextWrap::None,
            ..TextAttr::default()
        };

        assert_eq!(buffer.lines.len(), 2);
        assert!(cached_text_scene_depends_on_size(&attr, &buffer));
    }

    #[test]
    fn wrapping_clipping_or_alignment_keeps_text_scene_size_dependent() {
        let mut attr = TextAttr::default();
        assert!(cached_text_scene_depends_on_size(
            &attr,
            &cache_policy_buffer("label")
        ));

        attr.wrap = crate::text::TextWrap::None;
        attr.overflow = TextOverflow::Clip;
        assert!(cached_text_scene_depends_on_size(
            &attr,
            &cache_policy_buffer("label")
        ));

        attr.overflow = TextOverflow::Visible;
        attr.align = Some(crate::text::TextAlign::Center);
        assert!(cached_text_scene_depends_on_size(
            &attr,
            &cache_policy_buffer("label")
        ));

        attr.align = None;
        attr.color = crate::utils::brush::Brush::FourCorner {
            top_left: crate::utils::color::Color::WHITE,
            top_right: crate::utils::color::Color::WHITE,
            bottom_right: crate::utils::color::Color::WHITE,
            bottom_left: crate::utils::color::Color::WHITE,
        }
        .into();
        assert!(cached_text_scene_depends_on_size(
            &attr,
            &cache_policy_buffer("label")
        ));
    }

    #[test]
    fn unpainted_text_prepares_each_content_or_font_change_only_once() {
        with_build_context(|context| {
            let content = State::new("Initial property".to_owned());
            let mut text = Text::build(context).unwrap();
            text.text(&content);

            // Hidden and zero-area text can pass through layout repeatedly without painting.
            // Each input change must invalidate measurement once and retain the pending paint.
            for change in 0..4 {
                match change {
                    1 => {
                        text.font_size(24.0);
                    }
                    2 => {
                        text.set_buffer("Edited value");
                        text.mark_edited();
                    }
                    3 => content.set("External property".to_owned()),
                    _ => {}
                }
                let parent_visible = change % 2 != 0;
                text.before_compute_layout(context, parent_visible).unwrap();
                assert!(context.tree.is_dirty(text.id()).unwrap());
                context.compute_layout(text.id(), (400.0, 100.0)).unwrap();
                assert!(!context.tree.is_dirty(text.id()).unwrap());

                text.before_compute_layout(context, parent_visible).unwrap();
                assert!(
                    !context.tree.is_dirty(text.id()).unwrap(),
                    "unchanged, unpainted text invalidated layout again after change {change}"
                );
                assert!(text.props.base.is_dirty(Text::PAINT_DIRTY));
                assert_eq!(
                    buffer_text(&text.buffer.borrow()),
                    match change {
                        2 => "Edited value",
                        3 => "External property",
                        _ => "Initial property",
                    }
                );
                assert_eq!(
                    text.content_authority.get(),
                    if change == 2 {
                        TextContentAuthority::Buffer
                    } else {
                        TextContentAuthority::Property
                    }
                );
            }

            assert!(text.before_compute_layout(context, true).unwrap());
            assert!(!context.tree.is_dirty(text.id()).unwrap());
            assert!(text.props.base.is_dirty(Text::PAINT_DIRTY));
        });
    }

    #[test]
    fn first_layout_preserves_a_buffer_edit_over_stale_initial_property_content() {
        let mut tree = LayoutTree::new();
        let mut font_system = FontSystem::new();
        let redraw_signal = Rc::new(Cell::new(false));
        let mut event_hooks = EventHooks::default();
        let mut command_registry = CommandRegistry::default();
        let mut motion_manager = MotionManager::default();
        let mut scene = Scene::default();
        let mut caret_blink_timer = None;
        let mut context = BuildContext {
            tree: &mut tree,
            font_system: &mut font_system,
            default_font: Family::SansSerif,
            redraw_signal: &redraw_signal,
            event_hooks: &mut event_hooks,
            command_registry: &mut command_registry,
            motion_manager: &mut motion_manager,
            scene: &mut scene,
            caret_blink_timer: &mut caret_blink_timer,
            scale_factor: 1.0,
        };
        let mut text = Text::build(&mut context).unwrap();
        assert!(text.props.base.is_dirty(Text::CONTENT_DIRTY));

        text.set_buffer("Initial input value");
        text.mark_edited();
        text.before_compute_layout(&mut context, true).unwrap();

        assert_eq!(buffer_text(&text.buffer.borrow()), "Initial input value");
        assert_eq!(text.content_authority.get(), TextContentAuthority::Buffer);
    }

    #[test]
    fn edited_blank_lines_survive_style_rebuilds_with_their_original_line_endings() {
        crate::testing::with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            for value in ["", "\n", "\n\n", "\r\n\r\n", "\n\r\n"] {
                text.set_buffer(value);
                text.mark_edited();
                assert_eq!(buffer_text(&text.buffer.borrow()), value);
                text.before_compute_layout(ctx, true).unwrap();
                text.font_size(18.0);
                text.before_compute_layout(ctx, true).unwrap();
                assert_eq!(buffer_text(&text.buffer.borrow()), value);
            }
        });
    }

    #[test]
    fn reactive_content_change_takes_authority_back_from_an_edited_buffer() {
        let mut tree = LayoutTree::new();
        let mut font_system = FontSystem::new();
        let redraw_signal = Rc::new(Cell::new(false));
        let mut event_hooks = EventHooks::default();
        let mut command_registry = CommandRegistry::default();
        let mut motion_manager = MotionManager::default();
        let mut scene = Scene::default();
        let mut caret_blink_timer = None;
        let mut context = BuildContext {
            tree: &mut tree,
            font_system: &mut font_system,
            default_font: Family::SansSerif,
            redraw_signal: &redraw_signal,
            event_hooks: &mut event_hooks,
            command_registry: &mut command_registry,
            motion_manager: &mut motion_manager,
            scene: &mut scene,
            caret_blink_timer: &mut caret_blink_timer,
            scale_factor: 1.0,
        };
        let content = State::new("Initial property".to_owned());
        let mut text = Text::build(&mut context).unwrap();
        text.text(&content);
        text.before_compute_layout(&mut context, true).unwrap();
        text.props
            .base
            .remove_dirty(Text::CONTENT_DIRTY | Text::TEXT_DIRTY);

        text.set_buffer("Edited value");
        text.mark_edited();
        text.props.base.remove_dirty(Text::BUFFER_EDITED);
        assert_eq!(text.content_authority.get(), TextContentAuthority::Buffer);

        content.set("External property".to_owned());
        assert!(text.props.base.is_dirty(Text::CONTENT_DIRTY));
        text.before_compute_layout(&mut context, true).unwrap();

        assert_eq!(text.content_authority.get(), TextContentAuthority::Property);
        assert_eq!(buffer_text(&text.buffer.borrow()), "External property");
    }

    #[test]
    fn selectable_text_installs_one_shared_selection_and_command_surface() {
        let mut tree = LayoutTree::new();
        let mut font_system = FontSystem::new();
        let redraw_signal = Rc::new(Cell::new(false));
        let mut event_hooks = EventHooks::default();
        let mut command_registry = CommandRegistry::default();
        let mut motion_manager = MotionManager::default();
        let mut scene = Scene::default();
        let mut caret_blink_timer = None;
        let mut context = BuildContext {
            tree: &mut tree,
            font_system: &mut font_system,
            default_font: Family::SansSerif,
            redraw_signal: &redraw_signal,
            event_hooks: &mut event_hooks,
            command_registry: &mut command_registry,
            motion_manager: &mut motion_manager,
            scene: &mut scene,
            caret_blink_timer: &mut caret_blink_timer,
            scale_factor: 1.0,
        };
        let mut text = Text::build(&mut context).unwrap();
        text.set_buffer("select me");
        text.selectable(&mut context).unwrap();
        text.selectable(&mut context).unwrap();
        text.selection_handle().set(TextSelection::new(
            Some(cosmic_text::Cursor::new(0, 0)),
            Some(cosmic_text::Cursor::new(0, 6)),
        ));

        assert!(
            text.selection
                .as_ref()
                .is_some_and(|selection| selection.events_installed)
        );
        assert_eq!(text.selected_text().as_deref(), Some("select"));
        assert!(text.selection_commands().unwrap().copy.is_enabled());
        assert_eq!(text.get_base().get_cursor(), Some(CursorIcon::Text));
        let interaction = text.get_base().get_interaction().get();
        assert!(interaction.contains(Interaction::FOCUSABLE));
        assert!(interaction.contains(Interaction::DRAGGABLE));
    }

    #[test]
    fn ordinary_text_defers_selection_state_until_opt_in() {
        let mut tree = LayoutTree::new();
        let mut font_system = FontSystem::new();
        let redraw_signal = Rc::new(Cell::new(false));
        let mut event_hooks = EventHooks::default();
        let mut command_registry = CommandRegistry::default();
        let mut motion_manager = MotionManager::default();
        let mut scene = Scene::default();
        let mut caret_blink_timer = None;
        let mut context = BuildContext {
            tree: &mut tree,
            font_system: &mut font_system,
            default_font: Family::SansSerif,
            redraw_signal: &redraw_signal,
            event_hooks: &mut event_hooks,
            command_registry: &mut command_registry,
            motion_manager: &mut motion_manager,
            scene: &mut scene,
            caret_blink_timer: &mut caret_blink_timer,
            scale_factor: 1.0,
        };
        let mut text = Text::build(&mut context).unwrap();

        assert!(text.selection.is_none());
        let _selection = text.selection_handle();
        assert!(text.selection.is_some());
    }

    #[test]
    fn selectable_text_can_reinstall_events_after_teardown() {
        let mut tree = LayoutTree::new();
        let mut font_system = FontSystem::new();
        let redraw_signal = Rc::new(Cell::new(false));
        let mut event_hooks = EventHooks::default();
        let mut command_registry = CommandRegistry::default();
        let mut motion_manager = MotionManager::default();
        let mut scene = Scene::default();
        let mut caret_blink_timer = None;
        let mut context = BuildContext {
            tree: &mut tree,
            font_system: &mut font_system,
            default_font: Family::SansSerif,
            redraw_signal: &redraw_signal,
            event_hooks: &mut event_hooks,
            command_registry: &mut command_registry,
            motion_manager: &mut motion_manager,
            scene: &mut scene,
            caret_blink_timer: &mut caret_blink_timer,
            scale_factor: 1.0,
        };
        let mut text = Text::build(&mut context).unwrap();

        text.selectable(&mut context).unwrap();
        text.drop_events(&mut context).unwrap();
        assert!(!text.selection.as_ref().unwrap().events_installed);

        text.selectable(&mut context).unwrap();
        assert!(text.selection.as_ref().unwrap().events_installed);
    }

    #[test]
    fn direct_buffer_edit_restarts_clicks_and_reconciles_selection() {
        with_build_context(|context| {
            let mut text = Text::build(context).unwrap();
            text.set_buffer("alpha");
            text.get_buffer_mut()
                .shape_until_scroll(context.font_system, false);
            let selection = text.selection_handle();
            selection.pointer_pressed(1.0, 10.0).unwrap();
            selection.set(TextSelection::new(
                Some(cosmic_text::Cursor::new(0, 0)),
                Some(cosmic_text::Cursor::new(0, 5)),
            ));

            {
                let mut buffer = text.get_buffer_mut();
                buffer.set_text("x", &Attrs::new(), Shaping::Advanced, None);
                buffer.shape_until_scroll(context.font_system, false);
            }
            text.mark_edited();
            assert_eq!(selection.get(), TextSelection::default());

            selection.pointer_pressed(1.0, 10.0).unwrap();
            assert!(!selection.has_selection());
        });
    }
}
