use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use cosmic_text::{Buffer, Cursor};

use crate::{
    Brush, Command, Shortcut,
    build::{BuildContext, Widget},
    clipboard,
    input::Key,
    scene::event_ctx::EventCtx,
    text::TextSelectionColors,
    utils::color::Color,
    var::{State, StateCell, WatchHandle},
};

pub(super) mod caret;
pub(crate) mod document;
mod group;
pub use document::{
    TextSelectionDocument, TextSelectionHost, TextSelectionPolicy, TextSelectionPolicyReading,
    TextSelectionStyle, TextUserSelect,
};
pub use group::{
    TextGroupSelection, TextSelectionGroup, TextSelectionMember, TextSelectionPoint,
    TextSelectionSeparator,
};
mod geometry;
mod paint;
use crate::rendering::backend::kurbo::Affine;
pub use geometry::TextSelectionBox;
pub(super) use paint::{PaintReading, SelectionDecoration, SelectionPaint, UnderlineSelection};
mod word;

use word::TextWordSelectionPolicy;
pub use word::TextWordSelectionRule;

const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(500);
const DOUBLE_CLICK_DISTANCE: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct PointerPress {
    at: Instant,
    x: f32,
    y: f32,
}
impl PointerPress {
    fn near(self, x: f32, y: f32) -> bool {
        (x - self.x).abs() <= DOUBLE_CLICK_DISTANCE && (y - self.y).abs() <= DOUBLE_CLICK_DISTANCE
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PointerClickKind {
    Single,
    Double,
    Triple,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ActivePointerClickSequence {
    origin: PointerPress,
    previous: PointerPress,
    kind: PointerClickKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PointerClickSequence(Option<ActivePointerClickSequence>);

impl PointerClickSequence {
    fn advance(&mut self, current: PointerPress) -> PointerClickKind {
        if let Some(sequence) = &mut self.0
            && current
                .at
                .checked_duration_since(sequence.previous.at)
                .is_some_and(|elapsed| elapsed <= DOUBLE_CLICK_INTERVAL)
            && sequence.origin.near(current.x, current.y)
        {
            sequence.previous = current;
            // Store the finite click state itself. An integer count plus separately optional
            // origins represented impossible combinations and needed an unreachable branch.
            sequence.kind = match sequence.kind {
                PointerClickKind::Single => PointerClickKind::Double,
                PointerClickKind::Double => PointerClickKind::Triple,
                PointerClickKind::Triple => {
                    sequence.origin = current;
                    PointerClickKind::Single
                }
            };
            return sequence.kind;
        }
        self.0 = Some(ActivePointerClickSequence {
            origin: current,
            previous: current,
            kind: PointerClickKind::Single,
        });
        PointerClickKind::Single
    }

    fn exceeds_press_slop(self, x: f32, y: f32) -> bool {
        self.0.is_some_and(|sequence| !sequence.previous.near(x, y))
    }
}

/// The anchor and active cursor of a text selection.
///
/// A collapsed selection has equal cursors. [`Self::default`] represents no cursor yet.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TextSelection {
    anchor: Option<Cursor>,
    active: Option<Cursor>,
}

impl TextSelection {
    /// Create a selection from an optional anchor and active cursor.
    pub const fn new(anchor: Option<Cursor>, active: Option<Cursor>) -> Self {
        Self { anchor, active }
    }

    /// Create a collapsed selection at one cursor.
    pub const fn collapsed(cursor: Cursor) -> Self {
        Self::new(Some(cursor), Some(cursor))
    }

    /// Return the fixed selection anchor.
    pub const fn anchor(self) -> Option<Cursor> {
        self.anchor
    }

    /// Return the active selection cursor used as an editing caret.
    pub const fn active(self) -> Option<Cursor> {
        self.active
    }

    /// Return whether the range contains any text.
    pub fn has_range(self) -> bool {
        self.anchor
            .zip(self.active)
            .is_some_and(|(anchor, active)| cursor_position(anchor) != cursor_position(active))
    }

    /// Replace the active cursor while retaining the existing anchor.
    pub const fn with_active(mut self, active: Option<Cursor>) -> Self {
        self.active = active;
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TextHitLayout {
    transform: Affine,
    inverse: Option<Affine>,
    marker: Option<super::TextLineClampMarker>,
}

#[derive(Clone)]
pub(crate) struct TextSelectionAvailability {
    pub(crate) copy: StateCell<bool>,
    pub(crate) select_all: StateCell<bool>,
}

impl Default for TextSelectionAvailability {
    fn default() -> Self {
        Self {
            copy: StateCell::new(false),
            select_all: StateCell::new(false),
        }
    }
}

/// Cloneable access to the selection owned and painted by a [`crate::elements::Text`].
///
/// Editable components use this handle for cursor transactions while leaving glyph hit testing,
/// selection geometry, painting, and clipboard extraction inside `Text`.
#[derive(Clone)]
pub struct TextSelectionHandle {
    buffer: Rc<RefCell<Buffer>>,
    pub(super) flow: Rc<RefCell<super::flow::Prepared>>,
    pub(super) obscuring: Rc<RefCell<super::obscuring::Obscuring>>,
    selection: StateCell<TextSelection>,
    hit_layout: StateCell<TextHitLayout>,
    visible: StateCell<bool>,
    color: State<Brush>,
    foreground: State<Option<Brush>>,
    paint_style: Rc<geometry::PaintState>,
    _foreground_redraw_binding: Rc<WatchHandle>,
    _color_redraw_binding: Rc<WatchHandle>,
    redraw_signal: Rc<Cell<bool>>,
    pointer_click_sequence: Rc<Cell<PointerClickSequence>>,
    word_selection: Rc<RefCell<TextWordSelectionPolicy>>,
    pub(crate) availability: TextSelectionAvailability,
}

/// Clipboard and select-all commands for a native read-only text selection.
#[derive(Clone)]
pub struct TextSelectionCommands {
    pub copy: Command,
    pub select_all: Command,
}

impl TextSelectionCommands {
    pub const COPY_ID: &'static str = "edit.copy";
    pub const SELECT_ALL_ID: &'static str = "edit.select_all";

    pub(crate) fn new(selection: &TextSelectionHandle) -> Self {
        let copy_selection = selection.clone();
        let copy = Command::new(Self::COPY_ID, "Copy", move |ctx: &mut EventCtx<_>| {
            copy_selection.reset_pointer_sequence();
            copy_selection.copy_to_clipboard()?;
            ctx.request_redraw();
            Ok(())
        })
        .shortcut(primary_shortcut("c"))
        .with_enabled_state(&selection.availability.copy);

        let select_all_selection = selection.clone();
        let select_all = Command::new(
            Self::SELECT_ALL_ID,
            "Select all",
            move |ctx: &mut EventCtx<_>| {
                select_all_selection.reset_pointer_sequence();
                select_all_selection.select_all();
                ctx.request_redraw();
                Ok(())
            },
        )
        .shortcut(primary_shortcut("a"))
        .with_enabled_state(&selection.availability.select_all);

        Self { copy, select_all }
    }

    pub(crate) fn register(
        &self,
        owner: &impl Widget,
        ctx: &mut BuildContext<'_>,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            Rc::ptr_eq(&owner.get_base().get_redraw_signal(), ctx.redraw_signal),
            "Text selection owner belongs to another window"
        );
        ctx.validate_owner(owner.id())?;
        ctx.command_registry
            .register_batch(owner.id(), &[self.copy.clone(), self.select_all.clone()])
    }
}

impl TextSelectionHandle {
    #[cfg(test)]
    fn new(buffer: Rc<RefCell<Buffer>>, redraw_signal: Rc<Cell<bool>>) -> Self {
        Self::with_obscuring(buffer, Rc::default(), Rc::default(), redraw_signal)
    }
    pub(super) fn with_obscuring(
        buffer: Rc<RefCell<Buffer>>,
        obscuring: Rc<RefCell<super::obscuring::Obscuring>>,
        flow: Rc<RefCell<super::flow::Prepared>>,
        redraw_signal: Rc<Cell<bool>>,
    ) -> Self {
        let color = State::new(Brush::Solid(Color::rgba(0, 153, 255, 1.0)));
        let redraw_for_color = Rc::clone(&redraw_signal);
        let color_redraw_binding = Rc::new(color.watch(move || redraw_for_color.set(true)));
        let foreground = State::new(None);
        let redraw_for_foreground = Rc::clone(&redraw_signal);
        let foreground_redraw_binding =
            Rc::new(foreground.watch(move || redraw_for_foreground.set(true)));
        let handle = Self {
            buffer,
            flow,
            obscuring,
            selection: StateCell::new(TextSelection::default()),
            hit_layout: StateCell::new(TextHitLayout::default()),
            visible: StateCell::new(false),
            color,
            _color_redraw_binding: color_redraw_binding,
            foreground,
            paint_style: Rc::default(),
            _foreground_redraw_binding: foreground_redraw_binding,
            redraw_signal,
            pointer_click_sequence: Rc::new(Cell::new(PointerClickSequence::default())),
            word_selection: Rc::new(RefCell::new(TextWordSelectionPolicy::default())),
            availability: TextSelectionAvailability::default(),
        };
        handle.refresh_availability();
        handle
    }

    /// Return the current selection cursors.
    pub fn get(&self) -> TextSelection {
        self.selection.get_val()
    }

    /// Replace the current selection cursors.
    pub fn set(&self, selection: TextSelection) {
        if self.get() == selection {
            return;
        }
        self.selection.set(selection);
        self.refresh_availability();
        self.request_redraw();
    }

    /// Remove the current selection and caret position.
    pub fn clear(&self) {
        self.set(TextSelection::default());
    }

    /// Collapse the selection at the start of the buffer.
    pub fn collapse_to_start(&self) {
        self.set(TextSelection::collapsed(Cursor::new(0, 0)));
    }

    /// Apply one primary pointer press using the standard Text click sequence.
    ///
    /// A single press collapses the range at the hit glyph, a double press selects the Unicode
    /// word-bound segment, and a triple press selects the logical line.
    /// Invalid coordinates or custom word ranges return an error without committing the press.
    pub fn pointer_pressed(&self, x: f32, y: f32) -> crate::errors::Result<()> {
        if !x.is_finite() || !y.is_finite() {
            return Err(anyhow::anyhow!("text pointer coordinates must be finite").into());
        }
        let current = PointerPress {
            at: Instant::now(),
            x,
            y,
        };
        self.pointer_pressed_at(current, self.hit(x, y))
    }

    fn pointer_pressed_at(
        &self,
        current: PointerPress,
        cursor: Option<Cursor>,
    ) -> crate::errors::Result<()> {
        let previous_sequence = self.pointer_click_sequence.get();
        let mut sequence = previous_sequence;
        let click = sequence.advance(current);

        let selection = match click {
            PointerClickKind::Single => TextSelection::new(cursor, cursor),
            PointerClickKind::Double => match cursor {
                Some(cursor) => match self.selection_for_word_segment(cursor)? {
                    Some(selection) => selection,
                    None => return Ok(()),
                },
                None => TextSelection::default(),
            },
            PointerClickKind::Triple => cursor.map_or_else(TextSelection::default, |cursor| {
                selection_for_line(&self.buffer.borrow(), cursor)
            }),
        };
        // A rule may reset/reconfigure selection while it runs. Do not publish the retired
        // gesture over that newer state, and never advance the sequence on an invalid range.
        if self.pointer_click_sequence.get() != previous_sequence {
            return Ok(());
        }
        self.pointer_click_sequence.set(sequence);
        self.set(selection);
        self.set_visible(true);
        Ok(())
    }

    /// Begin a primary-pointer drag at its retained press origin and extend to the current point.
    pub fn pointer_drag_started(&self, start_x: f32, start_y: f32, x: f32, y: f32) {
        self.reset_pointer_sequence();
        self.collapse_at(start_x, start_y);
        self.extend_to(x, y);
        self.set_visible(true);
    }

    /// Forget a pending first press without changing the current range.
    pub fn reset_pointer_sequence(&self) {
        self.pointer_click_sequence
            .set(PointerClickSequence::default());
    }

    /// Add characters that subdivide the default Unicode word-bound segment.
    ///
    /// Pressing a separator selects that separator alone. This setting is ignored while a custom
    /// [`TextWordSelectionRule`] override is installed.
    pub fn add_word_separators(&self, separators: impl AsRef<str>) {
        let mut policy = self.word_selection.borrow_mut();
        let mut changed = false;
        for separator in separators.as_ref().chars() {
            if !policy.additional_separators.contains(&separator) {
                policy.additional_separators.push(separator);
                changed = true;
            }
        }
        drop(policy);
        if changed {
            self.reset_pointer_sequence();
        }
    }

    /// Remove every additional separator and retain the standard Unicode word-boundary rule.
    pub fn clear_word_separators(&self) {
        let changed = !self
            .word_selection
            .borrow()
            .additional_separators
            .is_empty();
        if changed {
            self.word_selection
                .borrow_mut()
                .additional_separators
                .clear();
            self.reset_pointer_sequence();
        }
    }

    /// Completely override the standard double-press word-selection rule.
    ///
    /// Additional separators are ignored until [`Self::clear_word_selection_rule`] is called.
    pub fn set_word_selection_rule(&self, rule: impl TextWordSelectionRule + 'static) {
        self.word_selection.borrow_mut().override_rule = Some(Rc::new(rule));
        self.reset_pointer_sequence();
    }

    /// Restore Unicode word selection with any configured additional separators.
    pub fn clear_word_selection_rule(&self) {
        let changed = self.word_selection.borrow().override_rule.is_some();
        if changed {
            self.word_selection.borrow_mut().override_rule = None;
            self.reset_pointer_sequence();
        }
    }

    /// Collapse the selection at the glyph nearest a window-space point.
    pub fn collapse_at(&self, x: f32, y: f32) -> Option<Cursor> {
        let cursor = self.hit(x, y);
        self.set(TextSelection::new(cursor, cursor));
        cursor
    }

    /// Extend the active end of the selection to the glyph nearest a window-space point.
    pub fn extend_to(&self, x: f32, y: f32) -> Option<Cursor> {
        let cursor = self.hit(x, y);
        let mut selection = self.get();
        if selection.anchor().is_none() {
            selection = TextSelection::new(cursor, cursor);
        } else {
            selection = selection.with_active(cursor);
        }
        self.set(selection);
        cursor
    }

    /// Select all text currently stored in the owning `Text` buffer.
    pub fn select_all(&self) {
        let selection = {
            let buffer = self.buffer.borrow();
            selection_for_buffer(&buffer)
        };
        self.set(selection);
    }

    /// Return whether the current range contains text.
    pub fn has_selection(&self) -> bool {
        self.get().has_range()
    }

    /// Return the selected UTF-8 text, preserving line breaks as `\n`.
    pub fn selected_text(&self) -> Option<String> {
        if self.is_obscured() {
            return None;
        }
        selected_text(&self.buffer.borrow(), self.get())
    }

    /// Whether password presentation currently prevents selected-text/clipboard extraction.
    pub fn is_obscured(&self) -> bool {
        self.obscuring.borrow().enabled.get()
    }

    fn visual_range(&self, range: TextSelection) -> Option<(Rc<RefCell<Buffer>>, TextSelection)> {
        let obscuring = self.obscuring.borrow();
        if obscuring.enabled.get() {
            Some((
                obscuring.buffer.clone()?,
                obscuring.range(&self.buffer.borrow(), range)?,
            ))
        } else {
            Some((self.buffer.clone(), range))
        }
    }

    /// Copy the current range to the system clipboard.
    ///
    /// Returns `Ok(false)` when the selection is empty.
    pub fn copy_to_clipboard(&self) -> anyhow::Result<bool> {
        let Some(text) = self.selected_text() else {
            return Ok(false);
        };
        clipboard::set_text(text)?;
        Ok(true)
    }

    /// Show or hide selection paint without discarding the retained range.
    pub fn set_visible(&self, visible: bool) {
        if self.is_visible() == visible {
            return;
        }
        self.visible.set(visible);
        self.request_redraw();
    }

    /// Return whether selection paint is currently visible.
    pub fn is_visible(&self) -> bool {
        self.visible.get_val()
    }

    /// Return the local selection highlight brush. Setting it overrides inherited colors.
    pub fn color_state(&self) -> State<Brush> {
        self.color.clone()
    }

    /// Local selected-glyph foreground. Setting None restores each original span's ink.
    /// This changes painting only; it never changes source, shaping, or selection cursors.
    pub fn foreground_state(&self) -> State<Option<Brush>> {
        self.foreground.clone()
    }

    fn paint_colors(&self, defaults: Option<TextSelectionColors>) -> (Brush, Option<Brush>) {
        // Source revisions distinguish a local declaration from the initial handle value.
        // A background-only declaration keeps the original span ink.
        let defaults = defaults.filter(|_| self.color.revision() == 0);
        let background = defaults
            .map(|colors| Brush::Solid(colors.background))
            .unwrap_or_else(|| self.color.get_ref().clone());
        let foreground = if self.foreground.revision() == 0 {
            defaults
                .and_then(|colors| colors.foreground)
                .map(Brush::Solid)
        } else {
            self.foreground.get_ref().clone()
        };
        (background, foreground)
    }

    /// Observe cursor-range changes.
    pub fn watch(&self, callback: impl Fn(TextSelection) + 'static) -> WatchHandle {
        self.selection.watch(callback)
    }

    pub(crate) fn set_presentation(&self, transform: Affine, inverse: Option<Affine>) {
        let mut layout = self.hit_layout.get_val();
        layout.transform = transform;
        // Rank loss is known before affine composition. Re-inverting the rounded product
        // here could manufacture selectable geometry in an actually collapsed subtree.
        layout.inverse = inverse;
        self.hit_layout.set_if_changed(layout);
    }

    pub(crate) fn set_line_clamp_marker(&self, marker: Option<super::TextLineClampMarker>) {
        let mut layout = self.hit_layout.get_val();
        layout.marker = marker;
        self.hit_layout.set_if_changed(layout);
    }

    pub(crate) fn refresh_availability(&self) {
        // Availability depends on validated endpoints, not an allocated copy of the selected
        // text. Line breaks are content too, including a buffer containing only newlines.
        let copy = !self.is_obscured()
            && ordered_range(self.get()).is_some_and(|(start, end)| {
                let buffer = self.buffer.borrow();
                cursor_is_valid(&buffer, start) && cursor_is_valid(&buffer, end)
            });
        self.availability.copy.set_if_changed(copy);
        let has_text = selection_for_buffer(&self.buffer.borrow()).has_range();
        self.availability.select_all.set_if_changed(has_text);
    }

    pub(crate) fn reconcile_with_buffer(&self) {
        let selection = self.get();
        let is_valid = {
            let buffer = self.buffer.borrow();
            selection
                .anchor()
                .is_none_or(|cursor| cursor_is_valid(&buffer, cursor))
                && selection
                    .active()
                    .is_none_or(|cursor| cursor_is_valid(&buffer, cursor))
        };
        if is_valid {
            self.refresh_availability();
        } else {
            self.clear();
        }
    }

    /// Prepared logical line boxes of the visible selection, before ancestor clipping.
    /// Selection paint may additionally cover font overflow and line-end continuation space.
    /// Querying these boxes does not shape text or change the user's selection.
    pub fn selection_rects(&self) -> Vec<(f32, f32, f32, f32)> {
        if !self.is_visible() {
            return Vec::new();
        }
        let layout = self.hit_layout.get_val();
        if layout.inverse.is_none() {
            return Vec::new();
        }
        self.visual_range(self.get())
            .and_then(|(buffer, range)| {
                range_rects(
                    &buffer.borrow(),
                    Some(&self.flow.borrow()),
                    range,
                    layout.transform,
                )
            })
            .unwrap_or_default()
    }

    #[doc(hidden)]
    pub fn caret_rect(
        &self,
        fallback_line_height: f32,
        caret_width: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        let target = self
            .get()
            .active()
            .or(self.get().anchor())
            .unwrap_or_else(|| Cursor::new(0, 0));
        let layout = self.hit_layout.get_val();
        layout.inverse?;
        self.local_caret_rect(target, fallback_line_height, caret_width)
            .map(|rect| super::geometry::transform_rect(layout.transform, rect))
    }

    fn local_caret_rect(
        &self,
        target: Cursor,
        fallback_line_height: f32,
        caret_width: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        let (buffer, range) = self.visual_range(TextSelection::collapsed(target))?;
        caret::rect(
            &buffer.borrow(),
            Some(&self.flow.borrow()),
            range.active()?,
            (0., 0.),
            fallback_line_height,
            caret_width,
        )
    }

    fn squared_distance_to_hit_caret(&self, position: (f32, f32)) -> Option<f64> {
        use crate::rendering::backend::kurbo::Point;

        let cursor = self.hit(position.0, position.1)?;
        let (x, y, _, height) = self.local_caret_rect(cursor, 0., 0.)?;
        let transform = self.hit_layout.get_val().transform;
        let top = transform * Point::new(f64::from(x), f64::from(y));
        let bottom = transform * Point::new(f64::from(x), f64::from(y) + f64::from(height));
        let caret = bottom - top;
        let delta = Point::new(f64::from(position.0), f64::from(position.1)) - top;
        let squared_length = caret.dot(caret);
        let along = if squared_length > 0. {
            (delta.dot(caret) / squared_length).clamp(0., 1.)
        } else {
            0.
        };
        let distance = delta - caret * along;
        let squared = distance.dot(distance);
        squared.is_finite().then_some(squared)
    }

    fn hit(&self, x: f32, y: f32) -> Option<Cursor> {
        let layout = self.hit_layout.get_val();
        let inverse = layout.inverse?;
        let point =
            inverse * crate::rendering::backend::kurbo::Point::new(f64::from(x), f64::from(y));
        let (x, y) = (point.x as f32, point.y as f32);
        let marker = self
            .flow
            .borrow()
            .is_ready()
            .then_some(layout.marker)
            .flatten();
        if let Some(marker) = marker {
            let (left, top, width, height) = marker.bounds;
            if x >= left && x < left + width && y >= top && y < top + height {
                return Some(marker.cursor);
            }
        }
        let (buffer, _) = self.visual_range(TextSelection::default())?;
        let cursor = tileink::text_hit_runs(self.flow.borrow().runs(&buffer.borrow()), x, y)?;
        self.obscuring
            .borrow()
            .source_cursor(&self.buffer.borrow(), cursor)
    }

    fn request_redraw(&self) {
        self.redraw_signal.set(true);
    }
}

#[cfg(target_os = "macos")]
fn primary_shortcut(key: &str) -> Shortcut {
    Shortcut::new(Key::Character(key.into())).super_key()
}

#[cfg(not(target_os = "macos"))]
fn primary_shortcut(key: &str) -> Shortcut {
    Shortcut::new(Key::Character(key.into())).control()
}

fn selection_for_buffer(buffer: &Buffer) -> TextSelection {
    let Some(last_line) = buffer.lines.len().checked_sub(1) else {
        return TextSelection::collapsed(Cursor::new(0, 0));
    };
    let end = Cursor::new(last_line, buffer.lines[last_line].text().len());
    TextSelection::new(Some(Cursor::new(0, 0)), Some(end))
}

fn selection_for_line(buffer: &Buffer, cursor: Cursor) -> TextSelection {
    let Some(line) = buffer.lines.get(cursor.line) else {
        return TextSelection::default();
    };
    TextSelection::new(
        Some(Cursor::new(cursor.line, 0)),
        Some(Cursor::new(cursor.line, line.text().len())),
    )
}

fn ordered_range(selection: TextSelection) -> Option<(Cursor, Cursor)> {
    let (anchor, active) = selection.anchor().zip(selection.active())?;
    if cursor_position(anchor) == cursor_position(active) {
        return None;
    }
    Some(if cursor_position(anchor) <= cursor_position(active) {
        (anchor, active)
    } else {
        (active, anchor)
    })
}

fn cursor_position(cursor: Cursor) -> (usize, usize) {
    (cursor.line, cursor.index)
}

fn selected_text(buffer: &Buffer, selection: TextSelection) -> Option<String> {
    let (start, end) = ordered_range(selection)?;
    if !cursor_is_valid(buffer, start) || !cursor_is_valid(buffer, end) {
        return None;
    }
    let start_line = buffer.lines.get(start.line)?;
    let end_line = buffer.lines.get(end.line)?;

    let mut text = String::new();
    if start.line == end.line {
        text.push_str(&start_line.text()[start.index..end.index]);
        return Some(text);
    }
    text.push_str(&start_line.text()[start.index..]);
    text.push('\n');
    for line in &buffer.lines[start.line + 1..end.line] {
        text.push_str(line.text());
        text.push('\n');
    }
    text.push_str(&end_line.text()[..end.index]);
    Some(text)
}

fn cursor_is_valid(buffer: &Buffer, cursor: Cursor) -> bool {
    buffer.lines.get(cursor.line).is_some_and(|line| {
        cursor.index <= line.text().len() && line.text().is_char_boundary(cursor.index)
    })
}

/// Read only prepared line-box geometry; never replace the retained user selection.
pub(super) fn range_rects(
    buffer: &Buffer,
    prepared: Option<&super::flow::Prepared>,
    selection: TextSelection,
    transform: Affine,
) -> Option<Vec<(f32, f32, f32, f32)>> {
    range_rects_with_metrics(buffer, prepared, selection, transform, |run| {
        Some((run.line_top, run.line_height))
    })
}

/// Shared source validation and fragment widths; callers choose line or font-content extents.
pub(super) fn range_rects_with_metrics(
    buffer: &Buffer,
    prepared: Option<&super::flow::Prepared>,
    selection: TextSelection,
    transform: Affine,
    mut metrics: impl FnMut(&cosmic_text::LayoutRun<'_>) -> Option<(f32, f32)>,
) -> Option<Vec<(f32, f32, f32, f32)>> {
    crate::utils::transform::try_inverse(transform)?;
    if selection
        .anchor()
        .is_some_and(|cursor| !cursor_is_valid(buffer, cursor))
        || selection
            .active()
            .is_some_and(|cursor| !cursor_is_valid(buffer, cursor))
    {
        return None;
    }
    let Some((start, end)) = ordered_range(selection) else {
        return Some(Vec::new());
    };
    let mut rectangles = Vec::new();
    for run in super::flow::runs(buffer, prepared) {
        // Highlight resolves glyph boundaries within a participating paragraph. Restrict
        // source lines here; otherwise a range on the last paragraph selects every prior line.
        if run.line_i < start.line || run.line_i > end.line {
            continue;
        }
        for (x, width) in run.highlight(start, end) {
            let (top, height) = metrics(&run)?;
            rectangles.push(super::geometry::transform_rect(
                transform,
                (x, top, width, height),
            ));
        }
    }
    Some(rectangles)
}

#[cfg(test)]
mod foreground_tests;

#[cfg(test)]
mod tests {
    use cosmic_text::{Affinity, Attrs, FontSystem, Metrics, Shaping};

    use super::*;

    fn buffer(text: &str) -> Buffer {
        let mut font_system = FontSystem::new();
        let mut buffer = Buffer::new(&mut font_system, Metrics::new(16.0, 20.0));
        buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut font_system, false);
        buffer
    }

    #[test]
    fn selected_text_preserves_utf8_and_multiline_boundaries() {
        let buffer = buffer("a短\nsecond");
        let selection =
            TextSelection::new(Some(Cursor::new(0, 1)), Some(Cursor::new(1, "sec".len())));

        assert_eq!(
            selected_text(&buffer, selection).as_deref(),
            Some("短\nsec")
        );
    }

    #[test]
    fn invalid_external_cursor_is_rejected_without_panicking() {
        let buffer = buffer("short");
        let selection =
            TextSelection::new(Some(Cursor::new(0, 0)), Some(Cursor::new(0, usize::MAX)));

        assert!(selected_text(&buffer, selection).is_none());
    }

    #[test]
    fn invalid_external_cursors_never_produce_selection_paint() {
        let selection = selection_handle("a短");
        selection.set_visible(true);

        for invalid in [Cursor::new(1, 0), Cursor::new(0, 2)] {
            selection.set(TextSelection::new(Some(Cursor::new(0, 0)), Some(invalid)));
            assert!(selection.selection_rects().is_empty());
        }
    }

    #[test]
    fn cursor_validation_accepts_utf8_boundaries_and_rejects_partial_codepoints() {
        let buffer = buffer("a短");

        assert!(cursor_is_valid(&buffer, Cursor::new(0, 1)));
        assert!(cursor_is_valid(&buffer, Cursor::new(0, "a短".len())));
        assert!(!cursor_is_valid(&buffer, Cursor::new(0, 2)));
        assert!(!cursor_is_valid(&buffer, Cursor::new(1, 0)));
    }

    #[test]
    fn affinity_does_not_turn_one_text_position_into_a_range() {
        let selection = TextSelection::new(
            Some(Cursor::new_with_affinity(0, 1, Affinity::Before)),
            Some(Cursor::new_with_affinity(0, 1, Affinity::After)),
        );

        assert!(!selection.has_range());
        assert!(ordered_range(selection).is_none());
    }

    #[test]
    fn newline_only_text_has_real_content_for_native_selection_commands() {
        for text in ["\n", "\r\n", "\n\n", "🙂"] {
            let selection = selection_handle(text);
            let commands = TextSelectionCommands::new(&selection);
            assert!(
                commands.select_all.is_enabled(),
                "Select all ignored {text:?}"
            );
            selection.select_all();
            assert!(commands.copy.is_enabled());
            assert!(selection.selected_text().is_some());
            selection.clear();
            assert!(!commands.copy.is_enabled());
        }
        let empty = selection_handle("");
        assert!(!TextSelectionCommands::new(&empty).select_all.is_enabled());
    }

    #[test]
    fn select_all_reaches_the_end_of_the_last_line() {
        let buffer = buffer("first\n最后");
        let selection = selection_for_buffer(&buffer);

        assert_eq!(
            selected_text(&buffer, selection).as_deref(),
            Some("first\n最后")
        );
    }

    #[test]
    fn double_press_selects_only_the_hit_path_segment() {
        let value = "app::button::Button";
        let segment_start = value.find("button").unwrap();
        let selection = selection_handle(value);
        let now = Instant::now();
        let cursor = Cursor::new_with_affinity(0, segment_start + 2, Affinity::After);

        selection
            .pointer_pressed_at(pointer_press(now, 20.0), Some(cursor))
            .unwrap();
        selection
            .pointer_pressed_at(
                pointer_press(now + Duration::from_millis(100), 20.0),
                Some(cursor),
            )
            .unwrap();

        assert_eq!(selection.selected_text().as_deref(), Some("button"));
    }

    #[test]
    fn double_press_uses_unicode_boundaries_at_a_trailing_cursor() {
        let value = "path::café";
        let selection = selection_handle(value);
        let now = Instant::now();
        let cursor = Cursor::new_with_affinity(0, value.len(), Affinity::Before);

        selection
            .pointer_pressed_at(pointer_press(now, 20.0), Some(cursor))
            .unwrap();
        selection
            .pointer_pressed_at(
                pointer_press(now + Duration::from_millis(100), 20.0),
                Some(cursor),
            )
            .unwrap();

        assert_eq!(selection.selected_text().as_deref(), Some("café"));
    }

    #[test]
    fn additional_word_separators_subdivide_the_unicode_segment() {
        let value = "gfx_ui.button.primary";
        let selection = selection_handle(value);
        selection.add_word_separators(".");

        double_press_at(
            &selection,
            Cursor::new(0, value.find("button").unwrap() + 2),
        );
        assert_eq!(selection.selected_text().as_deref(), Some("button"));

        double_press_at(
            &selection,
            Cursor::new_with_affinity(0, value.find('.').unwrap(), Affinity::After),
        );
        assert_eq!(selection.selected_text().as_deref(), Some("."));
    }

    #[test]
    fn custom_word_rule_completely_overrides_unicode_and_additional_separators() {
        let value = "alpha.beta";
        let selection = selection_handle(value);
        selection.add_word_separators(".");
        selection.set_word_selection_rule(|text: &str, _| Some(0..text.len()));

        double_press_at(&selection, Cursor::new(0, value.find("beta").unwrap() + 1));

        assert_eq!(selection.selected_text().as_deref(), Some(value));
    }

    #[test]
    fn clearing_the_override_restores_additional_separators() {
        let value = "alpha.beta";
        let selection = selection_handle(value);
        selection.add_word_separators(".");
        selection.set_word_selection_rule(|text: &str, _| Some(0..text.len()));
        selection.clear_word_selection_rule();

        double_press_at(&selection, Cursor::new(0, value.find("beta").unwrap() + 1));

        assert_eq!(selection.selected_text().as_deref(), Some("beta"));
    }

    #[test]
    fn invalid_custom_word_ranges_preserve_the_selection_and_click_sequence() {
        let value = "path::café";
        let selection = selection_handle(value);
        let cursor = Cursor::new(0, value.len());
        for range in [
            1..usize::MAX,
            9..10,
            10..11,
            2..2,
            std::ops::Range { start: 8, end: 7 },
            0..4,
            0..12,
        ] {
            selection.set_word_selection_rule(move |_: &str, _| Some(range.clone()));
            let now = Instant::now();
            selection
                .pointer_pressed_at(pointer_press(now, 20.0), Some(cursor))
                .unwrap();
            selection.select_all();
            let accepted = selection.get();
            let sequence = selection.pointer_click_sequence.get();

            let error = selection
                .pointer_pressed_at(
                    pointer_press(now + Duration::from_millis(100), 20.0),
                    Some(cursor),
                )
                .unwrap_err();

            assert!(error.to_string().contains("word-selection range"));
            assert_eq!(selection.get(), accepted);
            assert_eq!(selection.pointer_click_sequence.get(), sequence);
        }
        let accepted = selection.get();
        let sequence = selection.pointer_click_sequence.get();
        for (x, y) in [(f32::NAN, 0.0), (0.0, f32::INFINITY)] {
            assert!(selection.pointer_pressed(x, y).is_err());
            assert_eq!(selection.get(), accepted);
            assert_eq!(selection.pointer_click_sequence.get(), sequence);
        }
    }

    #[test]
    fn reconfiguring_a_word_rule_retires_its_pending_pointer_selection() {
        let selection = selection_handle("alpha.beta");
        let reconfigured = selection.clone();
        selection.set_word_selection_rule(move |text: &str, _| {
            reconfigured.clear_word_selection_rule();
            reconfigured.collapse_to_start();
            Some(0..text.len())
        });

        double_press_at(&selection, Cursor::new(0, 7));

        assert_eq!(selection.get(), TextSelection::collapsed(Cursor::new(0, 0)));
        assert!(selection.pointer_click_sequence.get().0.is_none());
    }

    #[test]
    fn custom_word_rule_can_decline_selection() {
        let selection = selection_handle("alpha");
        selection.set_word_selection_rule(|_: &str, _| None);

        double_press_at(&selection, Cursor::new(0, 2));

        assert!(!selection.has_selection());
    }

    #[test]
    fn triple_press_selects_only_the_hit_logical_line() {
        let value = "first\nsecond line\nthird";
        let selection = selection_handle(value);
        let now = Instant::now();
        let cursor = Cursor::new_with_affinity(1, 3, Affinity::After);

        for offset_ms in [0, 100, 200] {
            selection
                .pointer_pressed_at(
                    pointer_press(now + Duration::from_millis(offset_ms), 20.0),
                    Some(cursor),
                )
                .unwrap();
        }

        assert_eq!(selection.selected_text().as_deref(), Some("second line"));
    }

    #[test]
    fn distant_or_late_presses_restart_the_click_sequence() {
        let mut sequence = PointerClickSequence::default();
        let now = Instant::now();

        assert_eq!(
            sequence.advance(pointer_press(now, 20.0)),
            PointerClickKind::Single
        );
        assert_eq!(
            sequence.advance(pointer_press(now + Duration::from_millis(501), 20.0)),
            PointerClickKind::Single
        );
        assert_eq!(
            sequence.advance(pointer_press(now + Duration::from_millis(550), 26.0)),
            PointerClickKind::Single
        );
    }

    #[test]
    fn fourth_nearby_press_starts_a_new_click_sequence() {
        let mut sequence = PointerClickSequence::default();
        let now = Instant::now();
        let kinds = [0, 100, 200, 300].map(|offset_ms| {
            sequence.advance(pointer_press(now + Duration::from_millis(offset_ms), 20.0))
        });

        assert_eq!(
            kinds,
            [
                PointerClickKind::Single,
                PointerClickKind::Double,
                PointerClickKind::Triple,
                PointerClickKind::Single,
            ]
        );
    }

    fn selection_handle(text: &str) -> TextSelectionHandle {
        TextSelectionHandle::new(
            Rc::new(RefCell::new(buffer(text))),
            Rc::new(Cell::new(false)),
        )
    }

    fn pointer_press(at: Instant, x: f32) -> PointerPress {
        PointerPress { at, x, y: 10.0 }
    }

    fn double_press_at(selection: &TextSelectionHandle, cursor: Cursor) {
        let now = Instant::now();
        selection
            .pointer_pressed_at(pointer_press(now, 20.0), Some(cursor))
            .unwrap();
        selection
            .pointer_pressed_at(
                pointer_press(now + Duration::from_millis(100), 20.0),
                Some(cursor),
            )
            .unwrap();
    }
    #[test]
    fn fractional_line_metrics_share_caret_selection_and_hit_boxes() {
        use crate::{
            build::Widget,
            elements::Text,
            testing::{semantic_snapshot, with_build_context},
        };
        with_build_context(|ctx| {
            let height = StateCell::new(19.25);
            let mut text = Text::build(ctx).unwrap();
            text.text("Alpha\n\nBeta".to_owned())
                .font_size(14.0)
                .line_height(&height);
            let selection = text.selection_handle();
            selection.set_visible(true);
            for line_height in [19.25, 20.0, 21.25] {
                height.set(line_height);
                semantic_snapshot(text.as_mut(), ctx, (300.0, 150.0)).unwrap();
                let buffer = text.get_buffer();
                let runs: Vec<_> = tileink::text_layout_runs(&buffer).collect();
                assert_eq!(runs.len(), 3);
                selection.set(TextSelection::collapsed(Cursor::new(2, 2)));
                let caret = selection.caret_rect(line_height, 1.0).unwrap();
                assert_eq!(caret.1, runs[2].line_top);
                assert_eq!(caret.3, line_height);
                selection.set(TextSelection::new(
                    Some(Cursor::new(0, 0)),
                    Some(Cursor::new(2, 4)),
                ));
                for (_, y, _, h) in selection.selection_rects() {
                    assert!(runs.iter().any(|run| run.line_top == y));
                    assert_eq!(h, line_height);
                }
                for run in &runs {
                    let cursor = selection
                        .hit(4.0, run.line_top + line_height * 0.5)
                        .unwrap();
                    assert_eq!(cursor.line, run.line_i);
                }
            }
        });
    }
    #[test]
    fn centered_text_hit_before_the_first_glyph_places_the_caret_at_the_start() {
        use crate::{
            build::Widget,
            elements::Text,
            layout::StyleExt,
            prelude::*,
            testing::{semantic_snapshot, with_build_context},
            text::TextAlign,
        };
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text("abc".to_owned())
                .font_size(14.0)
                .line_height(20.0)
                .align(TextAlign::Center)
                .width(px(200.0))
                .height(px(20.0));
            let selection = text.selection_handle();
            semantic_snapshot(text.as_mut(), ctx, (200.0, 20.0)).unwrap();
            assert!(text.get_buffer().layout_runs().next().unwrap().glyphs[0].x > 1.0);
            assert_eq!(selection.hit(1.0, 10.0).unwrap().index, 0);
            assert_eq!(selection.hit(199.0, 10.0).unwrap().index, 3);
        });
    }

    #[test]
    fn empty_paragraphs_keep_their_own_caret_line_box() {
        use crate::{
            build::Widget,
            elements::Text,
            testing::{semantic_snapshot, with_build_context},
        };
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text("\n\nTail".to_owned())
                .font_size(14.0)
                .line_height(19.25);
            let selection = text.selection_handle();
            semantic_snapshot(text.as_mut(), ctx, (300.0, 150.0)).unwrap();
            for line in [0, 1] {
                selection.set(TextSelection::collapsed(Cursor::new(line, 0)));
                let caret = selection
                    .caret_rect(19.25, 1.0)
                    .expect("an empty paragraph still has a caret");
                assert_eq!(caret.1, line as f32 * 19.25);
                assert_eq!(caret.3, 19.25);
            }
        });
    }
    #[test]
    fn soft_wrap_caret_uses_the_cursor_affinity() {
        use crate::{
            build::Widget,
            elements::Text,
            layout::StyleExt,
            prelude::*,
            testing::{semantic_snapshot, with_build_context},
            text::TextWrap,
        };
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text("ABCDEFGHIJKLMN".to_owned())
                .font_size(14.0)
                .line_height(19.25)
                .width(px(40.0))
                .height(px(150.0));
            text.wrap(TextWrap::Glyph);
            let selection = text.selection_handle();
            semantic_snapshot(text.as_mut(), ctx, (40.0, 150.0)).unwrap();
            let buffer = text.get_buffer();
            let runs: Vec<_> = tileink::text_layout_runs(&buffer).collect();
            assert!(runs.len() > 1);
            let boundary = runs[1].glyphs[0].start;
            assert_eq!(runs[0].glyphs.last().unwrap().end, boundary);
            selection.set(TextSelection::collapsed(Cursor::new_with_affinity(
                0,
                boundary,
                cosmic_text::Affinity::After,
            )));
            assert_eq!(
                selection.caret_rect(19.25, 1.0).unwrap().1,
                runs[1].line_top
            );
            selection.set(TextSelection::collapsed(Cursor::new_with_affinity(
                0,
                boundary,
                cosmic_text::Affinity::Before,
            )));
            assert_eq!(
                selection.caret_rect(19.25, 1.0).unwrap().1,
                runs[0].line_top
            );
        });
    }

    #[test]
    fn rtl_caret_uses_logical_start_at_the_physical_right_edge() {
        use crate::{
            build::Widget,
            elements::Text,
            testing::{semantic_snapshot, with_build_context},
        };
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text("אבג".to_owned())
                .font_size(14.0)
                .line_height(20.0);
            let selection = text.selection_handle();
            semantic_snapshot(text.as_mut(), ctx, (200.0, 60.0)).unwrap();
            let buffer = text.get_buffer();
            let run = tileink::text_layout_runs(&buffer).next().unwrap();
            assert!(run.rtl);
            for glyph in run.glyphs {
                selection.set(TextSelection::collapsed(Cursor::new_with_affinity(
                    0,
                    glyph.start,
                    cosmic_text::Affinity::After,
                )));
                assert_eq!(
                    selection.caret_rect(20.0, 1.0).unwrap().0,
                    glyph.x + glyph.w - 1.0
                );
            }
        });
    }

    #[test]
    fn centered_empty_caret_uses_the_text_alignment() {
        use crate::{
            build::Widget,
            elements::Text,
            layout::StyleExt,
            prelude::*,
            testing::{semantic_snapshot, with_build_context},
            text::TextAlign,
        };
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text(String::new())
                .font_size(14.0)
                .line_height(20.0)
                .align(TextAlign::Center)
                .width(px(200.0))
                .height(px(20.0));
            let selection = text.selection_handle();
            semantic_snapshot(text.as_mut(), ctx, (200.0, 20.0)).unwrap();
            assert_eq!(selection.caret_rect(20.0, 1.0).unwrap().0, 99.0);
        });
    }
}
