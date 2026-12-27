use crate::build::{Recording, RecordingResultExt, RecordingStop};
use std::{
    cell::{Cell, Ref, RefCell, RefMut},
    rc::Rc,
    sync::Arc,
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
    interaction::{flags::Interaction, spatial_index::ClipRegion},
    layout::{
        layout::StyleExt,
        layout_style::Style,
        measure::{MeasureContext, TextMeasureContext},
    },
    rendering::backend::kurbo::{Affine, Point, Rect as KurboRect},
    scene::scene_ctx::SceneCtx,
    text::{
        Family, FontFeatures, TextAlign, TextAlignDirection, TextBaselineFit, TextDirection,
        TextEllipsize, TextSpanPaints, TextStretch, TextUnderline, TextWeight,
    },
    text_sys::{
        overflow::TextOverflow,
        wrap::{TextWrap, TextWrapStyle},
    },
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
pub(crate) use content::buffer_text;
use content::{TextContentAuthority, TextSource};
mod editing;
pub(crate) mod flow;
mod geometry;
pub use flow::TextPreparedLayout;
pub use geometry::TextRangeGeometry;
use geometry::sync_buffer_size_to_bounds;
mod font_matching;
#[cfg(test)]
mod geometry_tests;
mod inheritance;
mod inline;
mod inline_ellipsis;
mod local_selection;
mod metrics;
mod obscuring;
mod paint;
mod selection;
mod underlines;
mod visual_clusters;

pub use editing::TextEditHandle;
pub use flow::{TextInlineObject, TextInlinePlacement, TextWrapExclusion};

pub(crate) use selection::document::Registry as TextDocumentRegistry;
pub use selection::{
    TextGroupSelection, TextSelection, TextSelectionBox, TextSelectionCommands,
    TextSelectionDocument, TextSelectionGroup, TextSelectionHandle, TextSelectionHost,
    TextSelectionMember, TextSelectionPoint, TextSelectionPolicy, TextSelectionPolicyReading,
    TextSelectionSeparator, TextSelectionStyle, TextUserSelect, TextWordSelectionRule,
};

#[derive(Clone)]
pub(crate) struct TextAttr {
    pub(crate) font_size: VariableCell<f32>,
    pub(crate) line_height: VariableCell<f32>,
    pub(crate) normal_line_height: bool,
    baseline_fit: TextBaselineFit,
    pub(crate) family: Family,
    pub(crate) weight: VariableCell<TextWeight>,
    pub(crate) stretch: TextStretch,
    pub(crate) letter_spacing: VariableCell<f32>,
    pub(crate) font_features: FontFeatures,
    fallback_locale: Option<Arc<str>>,
    pub(crate) align: Option<TextAlign>,
    pub(crate) align_direction: Option<TextAlignDirection>,
    direction: Option<TextDirection>,
    pub(crate) wrap: TextWrap,
    pub(crate) wrap_style: TextWrapStyle,
    pub(crate) wrap_exclusion: Option<TextWrapExclusion>,
    inline_objects: flow::Objects,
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
            baseline_fit: TextBaselineFit::default(),
            family: Family::SansSerif, // replaced in Text::build from BuildContext::default_font
            weight: TextWeight::NORMAL.into(),
            stretch: TextStretch::default(),
            letter_spacing: 0.0.into(),
            font_features: FontFeatures::new(),
            fallback_locale: None,
            align: None,
            align_direction: None,
            direction: None,
            wrap: TextWrap::Word,
            wrap_style: TextWrapStyle::Auto,
            wrap_exclusion: None,
            inline_objects: flow::Objects::default(),
            overflow: TextOverflow::Visible,
            ellipsize: TextEllipsize::None.into(),
            color: Brush::Solid(Color::WHITE).into(),
            underline: None.into(),
            devtools_style: None,
        }
    }
}

impl TextAttr {
    fn cosmic_align(&self) -> Option<cosmic_text::Align> {
        self.align
            .unwrap_or(TextAlign::Start)
            .to_cosmic(self.align_direction)
    }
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

    fn resolved_cosmic_attrs(&self, fonts: &cosmic_text::FontSystem) -> Attrs<'static> {
        self.cosmic_attrs()
            .family(self.family.at_size(self.effective_font_size(), fonts))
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
    fallback: Option<local_selection::Fallback>,
}

impl TextSelectionState {
    fn new(
        buffer: Rc<RefCell<Buffer>>,
        obscuring: Rc<RefCell<obscuring::Obscuring>>,
        flow: Rc<RefCell<flow::Prepared>>,
        redraw_signal: Rc<Cell<bool>>,
    ) -> Self {
        let handle = TextSelectionHandle::with_obscuring(buffer, obscuring, flow, redraw_signal);
        let commands = TextSelectionCommands::new(&handle);
        let painting = selection::SelectionPaint::new();
        Self {
            handle,
            commands,
            painting,
            events_installed: false,
            fallback: None,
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
    glyph_placement: paint::Placement,
    repaintable_glyphs: Option<Box<paint::RepaintableGlyphs>>,
    content_box: KurboRect,
    flow: Rc<RefCell<flow::Prepared>>,
    // Root-cause fix: BUFFER_EDITED is a one-frame invalidation, while content ownership must
    // persist across later size and style rebuilds until the bound property actually changes.
    content_authority: Rc<Cell<TextContentAuthority>>,
    obscuring: Option<Rc<RefCell<obscuring::Obscuring>>>,
    selection: Option<TextSelectionState>,
    document: selection::document::Reading,

    pub(crate) props: TextProps,
    inheritance: inheritance::Inheritance,
    prepared_font: Option<(cosmic_text::Family<'static>, cosmic_text::Weight)>,
    underlines: underlines::Underlines,
}

impl Text {
    const COLOR_DIRTY: Flag = Flag::new(3);
    const TEXT_DIRTY: Flag = Flag::new(4);
    const BUFFER_EDITED: Flag = Flag::new(5);
    const PAINT_DIRTY: Flag = Flag::new(6);
    const CONTENT_DIRTY: Flag = Flag::new(7);
    const INHERITED_DIRTY: Flag = Flag::new(8);
    const ELLIPSIZE_DIRTY: Flag = Flag::new(9);
    const UNDERLINE_DIRTY: Flag = Flag::new(10);
    const REFLOW_DIRTY: Flag = Flag::new(11);

    /// Use the finite available width when intrinsic measurement encounters a soft wrap.
    /// Short paragraphs and explicit layout widths retain their normal dimensions.
    pub fn fit_wrapped_width(&mut self, enabled: bool) -> &mut Self {
        if self.props.fit_wrapped_width != enabled {
            self.props.fit_wrapped_width = enabled;
            self.props.base.add_dirty(Self::REFLOW_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        self
    }

    pub fn get_size(&self) -> (f32, f32) {
        self.props.base.get_size()
    }
    pub fn get_font_size(&self) -> f32 {
        self.props.attr.effective_font_size()
    }
    /// Current requested weight after preparation, including inheritance and explicit overrides.
    /// A static font's resolved shaping weight can differ; buffer attributes describe that face.
    pub fn get_font_weight(&self) -> TextWeight {
        self.props.attr.weight.get()
    }
    pub fn measure_text_size(
        &self,
        text: &str,
        font_system: &mut cosmic_text::FontSystem,
    ) -> (f32, f32) {
        let mut buffer = self.buffer.borrow().clone();
        let mut attrs = self.props.attr.resolved_cosmic_attrs(font_system);
        font_matching::resolve_weight(&mut attrs, font_system);
        buffer.set_text(
            text,
            &attrs,
            cosmic_text::Shaping::Advanced,
            self.props.attr.cosmic_align(),
        );
        buffer.set_metrics(cosmic_text::Metrics::new(
            self.props.attr.effective_font_size(),
            self.props.attr.effective_line_height(),
        ));
        buffer.set_wrap(cosmic_text::Wrap::None);
        buffer.set_size(None, None);
        font_matching::FallbackProjection::default().prepare(
            &mut buffer,
            self.props.attr.family,
            self.props.attr.fallback_locale.as_deref(),
            &font_matching::InlineFallbacks::default(),
            font_system,
        );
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
                &self.display_buffer().borrow(),
                Some(&self.flow.borrow()),
                self.display_range(range)?,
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
        let mut marker = self.source_marker()?;
        let transform = self.content_transform();
        self.inverse_content_transform()?;
        marker.bounds = geometry::transform_rect(transform, marker.bounds);
        Some(marker)
    }
    fn prepared_geometry_is_ready(&self) -> bool {
        // Paint-only changes must not retire prepared geometry or reshape source on hover.
        !(self.props.base.is_dirty(
            Self::CONTENT_DIRTY
                | Self::TEXT_DIRTY
                | Self::BUFFER_EDITED
                | Self::ELLIPSIZE_DIRTY
                | Self::REFLOW_DIRTY,
        ) || self.props.base.is_common_dirty(Self::LAYOUT_DIRTY)
            || !self.is_visible()
            || !self.flow.borrow().is_ready())
    }
    /// Read prepared visual lines without shaping or exposing an outstanding RefCell borrow.
    /// The source buffer retains logical paragraphs; display projections may choose other rows.
    pub fn with_prepared_layout<R>(
        &self,
        read: impl FnOnce(TextPreparedLayout<'_>) -> R,
    ) -> Option<R> {
        if !self.prepared_geometry_is_ready() {
            return None;
        }
        let display = self.display_buffer();
        let buffer = display.borrow();
        let flow = self.flow.borrow();
        Some(read(TextPreparedLayout {
            buffer: &buffer,
            prepared: &flow,
            content_to_window: self.content_transform(),
        }))
    }
    pub fn get_buffer(&self) -> Ref<'_, Buffer> {
        self.buffer.borrow()
    }
    pub fn get_buffer_mut(&mut self) -> RefMut<'_, Buffer> {
        let mut buffer = self.buffer.borrow_mut();
        let mut flow = self.flow.borrow_mut();
        if flow.restore_fallbacks(&mut buffer) {
            flow.invalidate();
            self.props.base.add_dirty(Self::REFLOW_DIRTY);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        }
        buffer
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
        let previous_rule = self.effective_line_height_rule();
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
        if self.has_rich_property() && previous_rule != self.effective_line_height_rule() {
            self.props.base.add_dirty(Self::TEXT_DIRTY);
        }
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
    /// Change the resting vertical glyph fit without reshaping or moving Text's layout box.
    pub fn baseline_fit(&mut self, fit: TextBaselineFit) -> &mut Self {
        self.inheritance.declared |= inheritance::BASELINE_FIT;
        if self.props.attr.baseline_fit != fit {
            self.props.attr.baseline_fit = fit;
            self.props.base.add_dirty(Self::PAINT_DIRTY);
            self.props.base.request_redraw();
        }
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
            Text::UNDERLINE_DIRTY,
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
    /// Inline edge direction for logical alignment; None restores paragraph-auto edges.
    /// This does not force bidi shaping or change the authored alignment itself.
    pub fn align_direction(
        &mut self,
        direction: impl Into<Option<TextAlignDirection>>,
    ) -> &mut Self {
        self.inheritance.declared |= inheritance::ALIGN_DIRECTION;
        self.props.attr.align_direction = direction.into();
        self.props.base.add_dirty(Self::TEXT_DIRTY);
        self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        self
    }
    /// Override the base bidi direction. Logical alignment can be authored separately.
    pub fn direction(&mut self, direction: TextDirection) -> &mut Self {
        self.inheritance.declared |= inheritance::DIRECTION;
        self.props.attr.direction = Some(direction);
        self.buffer
            .borrow_mut()
            .set_direction(direction.to_cosmic());
        self.flow.borrow_mut().invalidate();
        self.props.base.add_dirty(Self::TEXT_DIRTY);
        self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        self
    }

    pub fn mark_edited(&mut self) {
        {
            let mut flow = self.flow.borrow_mut();
            flow.inline_fallbacks.clear();
            flow.invalidate();
        }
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
    /// Choose the native line-breaking style without changing source or glyph shaping.
    pub fn wrap_style(&mut self, value: TextWrapStyle) -> &mut Self {
        self.inheritance.declared |= inheritance::WRAP_STYLE;
        if self.props.attr.wrap_style != value {
            self.props.attr.wrap_style = value;
            self.props.base.add_dirty(Self::REFLOW_DIRTY);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        self
    }
    /// Flow word-wrapped, unclamped rows around a separately laid out inline-start box.
    /// The box starts at the text block's top. Active exclusion uses greedy wrapping; the source
    /// and shaped clusters are preserved. Pass None to restore the authored wrap style.
    pub fn wrap_around_start(&mut self, exclusion: Option<TextWrapExclusion>) -> &mut Self {
        let exclusion = exclusion.filter(|value| value.is_valid());
        if self.props.attr.wrap_exclusion != exclusion {
            self.props.attr.wrap_exclusion = exclusion;
            self.props.base.add_dirty(Self::REFLOW_DIRTY);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        self
    }

    /// Supply the measured metrics of inline source objects. Place an object in a rich span
    /// containing U+FFFC with corresponding metadata. The owner reads prepared placements
    /// to position its own widgets. Updating metrics keeps the text and selection intact.
    pub fn set_inline_objects(
        &mut self,
        objects: impl IntoIterator<Item = TextInlineObject>,
    ) -> crate::errors::Result<&mut Self> {
        let objects = flow::Objects::new(objects)?;
        if self.props.attr.inline_objects != objects {
            self.props.attr.inline_objects = objects;
            self.flow.borrow_mut().invalidate();
            self.props.base.add_dirty(Self::REFLOW_DIRTY);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        Ok(self)
    }

    /// Choose an inline overflow marker, a paragraph ellipsis or a block line clamp.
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
            self.document.isolate();
            self.props.base.add_interaction(Interaction::EDITABLE);
        } else {
            self.props.base.remove_interaction(Interaction::EDITABLE);
        }
    }

    fn ensure_selection(&mut self) -> &mut TextSelectionState {
        let transform = self.content_transform();
        let inverse = self.inverse_content_transform();
        let marker = self.source_marker();
        let obscuring = self.ensure_obscuring();
        let state = self.selection.get_or_insert_with(|| {
            TextSelectionState::new(
                Rc::clone(&self.buffer),
                obscuring,
                self.flow.clone(),
                self.props.base.get_redraw_signal(),
            )
        });
        // Existing and late-created handles both follow the latest prepared content matrix.
        state.handle.set_presentation(transform, inverse);
        state.handle.set_line_clamp_marker(marker);
        state
    }

    /// Return the shared selection model owned and painted by this text.
    pub fn selection_handle(&mut self) -> TextSelectionHandle {
        self.ensure_selection().handle.clone()
    }

    /// Share the existing shaped buffer and selection with an external editable control.
    /// Edits invalidate layout only when content changes; cursor movement is paint-only.
    /// Creating the handle materializes pending characters before its first edit. Font-dependent
    /// inline attributes are resolved during preparation; reading a handle never requires fonts.
    pub fn editing_handle(&mut self) -> TextEditHandle {
        self.document.isolate();
        if self.props.base.is_dirty(Self::CONTENT_DIRTY) {
            self.materialize_logical_content();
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

    /// Override glyph ink only inside the visible selection.
    pub fn selection_foreground(&mut self, brush: impl Into<Brush>) -> &mut Self {
        self.ensure_selection()
            .handle
            .foreground_state()
            .set(Some(brush.into()));
        self
    }

    /// Restore each span's original ink inside the selection.
    pub fn clear_selection_foreground(&mut self) -> &mut Self {
        self.ensure_selection().handle.foreground_state().set(None);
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
        // Even physical left alignment can move an overwide RTL row as its host resizes.
        || buffer.layout_runs().next().is_some_and(|run| run.rtl)
        || !matches!(attr.cosmic_align(), None | Some(cosmic_text::Align::Left))
        || attr.overflow == TextOverflow::Clip
        || attr.ellipsize.get() != TextEllipsize::None
        || !matches!(*attr.color.get(), Brush::Solid(_))
}

#[derive(Clone)]
pub(crate) struct TextProps {
    content: TextSource,
    span_paints: Variable<TextSpanPaints>,
    fit_wrapped_width: bool,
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
            fit_wrapped_width: false,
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
            props
                .content
                .apply_text(&mut buffer, &props.attr.cosmic_attrs(), &props.attr);
            buffer.set_wrap(props.attr.wrap.to_cosmic());
            let buffer = Rc::new(RefCell::new(buffer));
            let text_edit = Text {
                id,
                style,
                buffer,
                cached_scene: CachedScene::new(build_context.scale_factor),
                glyph_placement: paint::Placement::default(),
                repaintable_glyphs: None,
                content_box: KurboRect::ZERO,
                flow: Rc::default(),
                content_authority: Rc::new(Cell::new(TextContentAuthority::Property)),
                obscuring: None,
                selection: None,
                document: selection::document::Reading::default(),
                inheritance: inheritance::Inheritance::new(build_context),
                prepared_font: None,
                underlines: underlines::Underlines::new(build_context),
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
        let content_changed = self
            .props
            .base
            .is_dirty(Self::CONTENT_DIRTY | Self::BUFFER_EDITED);
        let layout_inputs = Text::CONTENT_DIRTY
            | Text::TEXT_DIRTY
            | Text::BUFFER_EDITED
            | Text::ELLIPSIZE_DIRTY
            | Self::REFLOW_DIRTY;
        if self.props.base.is_dirty(layout_inputs) {
            let new_property = self.props.base.is_dirty(Text::CONTENT_DIRTY);
            let new_style = self.props.base.is_dirty(Text::TEXT_DIRTY);
            let masked = self
                .obscuring
                .as_ref()
                .is_some_and(|value| value.borrow().enabled.get());
            {
                let mut flow = self.flow.borrow_mut();
                if new_property || new_style || masked {
                    flow.restore_fallbacks(&mut self.buffer.borrow_mut());
                }
                let inline_leading = !masked && self.props.content.composes_inline_leading();
                flow.configure(&self.props.attr, build_context.font_system, inline_leading);
            }
            if new_property {
                self.materialize_property_content(build_context.font_system)?;
            } else if self.props.base.is_dirty(Text::TEXT_DIRTY) {
                self.rebuild_style_content(build_context.font_system)?;
            }
            if let Some(direction) = self.props.attr.direction {
                self.buffer
                    .borrow_mut()
                    .set_direction(direction.to_cosmic());
            }
            if !masked {
                self.flow
                    .borrow_mut()
                    .prepare_fallbacks(&mut self.buffer.borrow_mut(), build_context.font_system);
            }
            if let Some(obscuring) = &self.obscuring {
                obscuring.borrow_mut().prepare(
                    &self.buffer.borrow(),
                    &self.props.attr,
                    build_context.font_system,
                );
            }
            // Ellipsizing and obscuring affect prepared glyphs without replacing the source.
            self.display_buffer()
                .borrow_mut()
                .set_ellipsize(self.props.attr.ellipsize.get().to_cosmic());
            build_context.tree.set_node_context(
                self.id,
                Some(MeasureContext::Text(
                    TextMeasureContext::new(
                        self.display_buffer(),
                        self.props.attr.ellipsize.get().line_limit(),
                        self.flow.clone(),
                        self.props.attr.wrap,
                    )
                    .with_obscured_text(masked)
                    .with_fit_wrapped_width(self.props.fit_wrapped_width),
                )),
            )?;
            // Root-cause fix: hidden/zero-area text may not paint for many frames. Consume
            // prepared inputs now so they cannot repeatedly reset shaping and layout caches;
            // keep the scene invalid until a visible, non-empty paint actually rebuilds it.
            self.props.base.remove_dirty(layout_inputs);
            self.props.base.add_dirty(Text::PAINT_DIRTY);
            // Publish selection changes only after consuming these prepared inputs. Reentrant
            // source/binding updates then remain pending for their own preparation.
            if new_property {
                self.clear_property_selection();
            } else if new_style {
                self.reconcile_content_selection();
            }
        }
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            build_context
                .tree
                .set_widget_style(self.id(), &self.style)?;
            self.props.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        self.underlines
            .prepare(build_context, self.id, &mut self.props.base)?;
        self.prepare_document_selection(build_context, content_changed)?;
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
                self.display_buffer()
                    .borrow_mut()
                    .shape_until_scroll(ctx.font_system, false);
            }
            self.flow
                .borrow_mut()
                .prepare(ctx.font_system, &mut self.display_buffer().borrow_mut());
        }
        self.prepare_selection_paint(ctx.font_system);
        self.sync_selection_presentation();
        if let Some(selection) = &self.selection {
            selection.handle.set_line_clamp_marker(self.source_marker());
        }
        Ok(info)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        let clips = self.get_base().positioning_clips.clone();
        ctx.with_positioning_clips(clips.as_deref(), |ctx| {
            if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY)
                || self
                    .props
                    .base
                    .is_dirty(Self::INHERITED_DIRTY | Self::ELLIPSIZE_DIRTY | Self::REFLOW_DIRTY)
                || self.inheritance.registry_changed()
                || self.underlines.registry_changed()
            {
                return Recording::Break(RecordingStop::Retry(
                    crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                        widget: "Text",
                        id: self.id(),
                    },
                ));
            }
            if !self.is_visible()
                || !self.get_base().is_paint_visible()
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

            let ellipsize = self.props.attr.ellipsize.get();
            let overflow = if matches!(ellipsize, TextEllipsize::End(_) | TextEllipsize::InlineEnd)
            {
                TextOverflow::Clip
            } else {
                self.props.attr.overflow
            };
            let content_bounds =
                KurboRect::from_origin_size(Point::ORIGIN, self.content_box.size());
            // A first noncollapsed range can arrive after scene finalization. Prepare its lazy
            // paint metrics in this frame too; this never reshapes or invalidates prepared flow.
            self.prepare_selection_paint(ctx.font_system);
            let placement = self
                .props
                .base
                .content_paint_plan(self.id(), self.content_box.origin(), ctx)
                .recording()?;
            let paint = placement.transform;
            let dpi = ctx.target_canvas.scale_factor();
            let fit_baselines = self.props.attr.baseline_fit == TextBaselineFit::LayoutThenDevice;
            let glyph_placement = paint::Placement {
                glyph_x_phase: placement.glyph_x_phase(dpi),
                baseline_grid: fit_baselines
                    .then(|| placement.layout_baseline_grid(dpi))
                    .flatten(),
            };
            let phase_changed = glyph_placement != self.glyph_placement;
            let selection_reading = self.selection.as_ref().map(|selection| {
                selection::PaintReading::new(
                    &selection.handle,
                    content_bounds,
                    overflow,
                    ctx.target_canvas.scale_factor(),
                    glyph_placement,
                    self.inheritance.selection_colors_for(ctx.window_focused),
                    self.inheritance.selection_underline,
                )
            });
            let glyph_fill = ctx
                .text_glyph_fill
                .as_ref()
                .and_then(|scope| scope.project(paint));
            let needs_glyph_cache = glyph_fill.is_some()
                || selection_reading.as_ref().is_some_and(|reading| {
                    reading.foreground.is_some() || reading.decoration.is_some()
                });
            let size_dirty = self.props.base.is_common_dirty(Text::SIZE_DIRTY);
            let cached_scene_size_dependent = size_dirty
                && cached_text_scene_depends_on_size(
                    &self.props.attr,
                    &self.display_buffer().borrow(),
                );
            let needs_rebuild = !self
                .cached_scene
                .is_ready_for(ctx.target_canvas.scale_factor())
                || self.props.base.is_common_dirty(Text::UNINITIALIZED)
                || cached_scene_size_dependent
                || (needs_glyph_cache || phase_changed) && self.repaintable_glyphs.is_none()
                || self.props.base.is_dirty(
                    Text::TEXT_DIRTY
                        | Text::BUFFER_EDITED
                        | Text::COLOR_DIRTY
                        | Text::PAINT_DIRTY
                        | Text::UNDERLINE_DIRTY
                        | Text::CONTENT_DIRTY,
                );

            if needs_rebuild {
                sync_buffer_size_to_bounds(self);
                let span_paints = self.props.span_paints.get();
                let mut line_baselines = smallvec::SmallVec::new();
                let (layout, mut inline_ellipsis) = {
                    let display_buffer = self.display_buffer();
                    let mut buffer = display_buffer.borrow_mut();
                    let flow = self.flow.borrow();
                    let uses_runs = matches!(self.props.content, TextSource::Rich(_))
                        || self.content_authority.get() == TextContentAuthority::Buffer
                        || flow.has_projection()
                        || flow.clamp.info().is_some()
                        || !span_paints.entries().is_empty()
                        || fit_baselines;
                    if uses_runs || ellipsize == TextEllipsize::InlineEnd {
                        buffer.shape_until_scroll(ctx.font_system, false);
                    }
                    let inline_ellipsis = flow.inline_ellipsis(ctx.font_system, &buffer);
                    let layout = if uses_runs || !inline_ellipsis.is_empty() {
                        // The uniform layout has one brush and discards span paint identities.
                        // Reuse prepared glyphs instead of flattening colors or reshaping each span.
                        paint::PreparedText::Runs(ctx.text_context.layout_runs_filtered(
                            ctx.font_system,
                            flow.runs(&buffer).inspect(|run| {
                                if fit_baselines {
                                    line_baselines.push(run.line_y);
                                }
                            }),
                            |line, glyph| {
                                flow.includes(line, glyph) && inline_ellipsis.includes(line, glyph)
                            },
                        ))
                    } else {
                        paint::PreparedText::Uniform(
                            ctx.text_context.layout_buffer(ctx.font_system, &mut buffer),
                        )
                    };
                    (layout, inline_ellipsis)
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
                let marker = inline_ellipsis
                    .paint(ctx.font_system, ctx.text_context)
                    .or_else(|| {
                        self.flow
                            .borrow_mut()
                            .clamp
                            .paint(ctx.font_system, ctx.text_context)
                    });
                let underlines = self
                    .underline_fragments(&span_paints, &inline_ellipsis)
                    .recording()?;
                let prepared = paint::PreparedPaint {
                    layout,
                    line_baselines,
                    brush: text_brush,
                    clip: (overflow == TextOverflow::Clip).then_some(content_bounds),
                    marker,
                    paints: span_paints.clone(),
                    underlines,
                };
                if needs_glyph_cache {
                    // A paint-only change reuses both positioned glyphs and authored span ink.
                    self.repaintable_glyphs =
                        Some(Box::new(paint::RepaintableGlyphs::new(prepared)));
                } else {
                    self.cached_scene
                        .rebuild(
                            width as f32,
                            height as f32,
                            ctx.target_canvas.scale_factor(),
                            |scene| prepared.record(scene, glyph_placement, None, None, None),
                        )
                        .recording()?;
                    self.repaintable_glyphs = None;
                }
                self.props
                    .base
                    .remove_common_dirty(Text::UNINITIALIZED | Text::SIZE_DIRTY);
                self.props.base.remove_dirty(
                    Text::TEXT_DIRTY
                        | Text::BUFFER_EDITED
                        | Text::COLOR_DIRTY
                        | Text::PAINT_DIRTY
                        | Text::UNDERLINE_DIRTY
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

            let content_transform = self.content_transform();
            let content_inverse = self.inverse_content_transform();
            if let Some(glyphs) = &mut self.repaintable_glyphs {
                glyphs
                    .repaint(
                        ctx,
                        &mut self.cached_scene,
                        selection_reading.as_ref(),
                        glyph_fill,
                        paint::Geometry {
                            size: (width as f32, height as f32),
                            content: content_bounds,
                            placement: glyph_placement,
                            phase_changed,
                        },
                    )
                    .recording()?;
                if !needs_glyph_cache {
                    self.repaintable_glyphs = None;
                }
            }
            let id = self.id();
            if let (Some(selection), Some(reading)) = (&mut self.selection, &selection_reading) {
                selection
                    .handle
                    .set_presentation(content_transform, content_inverse);
                selection
                    .painting
                    .record(reading, ctx, id, content_bounds, paint)
                    .recording()?;
            }
            self.cached_scene
                .prepared(ctx.target_canvas.scale_factor())
                .recording()?
                .append_to_transform(ctx, self.id(), paint)
                .recording()?;
            self.glyph_placement = glyph_placement;
            Recording::Continue(())
        })
    }

    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove(self.id())?;
        Ok(())
    }
    fn drop_events(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_events(self.id())?;
        let document_owned = self.document.owns_selection();
        if let Some(selection) = &mut self.selection {
            if let Some(fallback) = selection.fallback.take() {
                fallback.deactivate(&mut self.props.base);
            }
            selection.events_installed = false;
            selection.handle.reset_pointer_sequence();
            // Local handler teardown does not retire the document root's selection adapter.
            if !document_owned {
                selection.handle.set_visible(false);
            }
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
        if !self.can_target_pointer_at(result, pos) {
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
    use cosmic_text::{Attrs, Buffer, FontSystem, Metrics, Shaping};

    use crate::{
        elements::build::Widget, input::CursorIcon, interaction::flags::Interaction,
        testing::with_build_context, text::TextOverflow, var::State,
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
            assert!(text.get_base().is_dirty(Text::UNDERLINE_DIRTY));
            assert!(!text.get_base().is_dirty(Text::TEXT_DIRTY));
            let buffer = text.get_buffer();
            let rects = crate::text_sys::decoration::underline_rects(
                tileink::text_layout_runs(&buffer),
                decoration,
                |_, _| true,
            )
            .unwrap();
            let runs: Vec<_> = tileink::text_layout_runs(&buffer).collect();
            assert_eq!(rects.len(), 2);
            for ((_, baseline, rect), run) in rects.iter().zip(runs) {
                assert_eq!(*baseline, run.line_y);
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
        with_build_context(|context| {
            let mut text = Text::build(context).unwrap();
            assert!(text.props.base.is_dirty(Text::CONTENT_DIRTY));

            text.set_buffer("Initial input value");
            text.mark_edited();
            text.before_compute_layout(context, true).unwrap();

            assert_eq!(buffer_text(&text.buffer.borrow()), "Initial input value");
            assert_eq!(text.content_authority.get(), TextContentAuthority::Buffer);
        });
    }

    #[test]
    fn edited_blank_lines_survive_style_rebuilds_with_their_original_line_endings() {
        with_build_context(|ctx| {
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
        with_build_context(|context| {
            let content = State::new("Initial property".to_owned());
            let mut text = Text::build(context).unwrap();
            text.text(&content);
            text.before_compute_layout(context, true).unwrap();
            text.props
                .base
                .remove_dirty(Text::CONTENT_DIRTY | Text::TEXT_DIRTY);

            text.set_buffer("Edited value");
            text.mark_edited();
            text.props.base.remove_dirty(Text::BUFFER_EDITED);
            assert_eq!(text.content_authority.get(), TextContentAuthority::Buffer);

            content.set("External property".to_owned());
            assert!(text.props.base.is_dirty(Text::CONTENT_DIRTY));
            text.before_compute_layout(context, true).unwrap();

            assert_eq!(text.content_authority.get(), TextContentAuthority::Property);
            assert_eq!(buffer_text(&text.buffer.borrow()), "External property");
        });
    }

    #[test]
    fn selectable_text_installs_one_shared_selection_and_command_surface() {
        with_build_context(|context| {
            let mut text = Text::build(context).unwrap();
            text.set_buffer("select me");
            text.selectable(context).unwrap();
            text.selectable(context).unwrap();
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
        });
    }

    #[test]
    fn ordinary_text_defers_selection_state_until_opt_in() {
        with_build_context(|context| {
            let mut text = Text::build(context).unwrap();

            assert!(text.selection.is_none());
            let _selection = text.selection_handle();
            assert!(text.selection.is_some());
        });
    }

    #[test]
    fn selectable_text_can_reinstall_events_after_teardown() {
        with_build_context(|context| {
            let mut text = Text::build(context).unwrap();

            text.selectable(context).unwrap();
            text.drop_events(context).unwrap();
            assert!(!text.selection.as_ref().unwrap().events_installed);

            text.selectable(context).unwrap();
            assert!(text.selection.as_ref().unwrap().events_installed);
        });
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
