//! One logical range projected onto existing native Text buffers; no copied shaping model.
use super::{
    TextSelection, TextSelectionCommands, TextSelectionHandle, cursor_is_valid, cursor_position,
    selected_text, selection_for_buffer,
};
use crate::ids::ElementId;
use cosmic_text::Cursor;
use rustc_hash::FxHashMap;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashSet,
    rc::Rc,
};

mod commands;
mod pointer;
mod source;
#[cfg(test)]
mod tests;

/// Rendered text boundaries differ from literal separators: an atomic box can contribute
/// its trailing break only when that box's text participates in the range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextSelectionSeparator {
    Literal(String),
    AfterText(String),
}
impl From<String> for TextSelectionSeparator {
    fn from(value: String) -> Self {
        Self::Literal(value)
    }
}
impl From<&str> for TextSelectionSeparator {
    fn from(value: &str) -> Self {
        Self::Literal(value.to_owned())
    }
}
impl TextSelectionSeparator {
    fn text(&self, preceding_text: bool) -> &str {
        match self {
            Self::Literal(text) => text,
            Self::AfterText(text) if preceding_text => text,
            Self::AfterText(_) => "",
        }
    }
}

/// One native text owner in authored order. The separator is emitted only when a selection
/// crosses into this member; use LF for blockified flex items and "" for an inline continuation.
#[derive(Clone)]
pub struct TextSelectionMember {
    pub id: ElementId,
    pub selection: TextSelectionHandle,
    pub separator_before: TextSelectionSeparator,
}
impl TextSelectionMember {
    pub fn new(
        id: ElementId,
        selection: TextSelectionHandle,
        separator_before: impl Into<TextSelectionSeparator>,
    ) -> Self {
        Self {
            id,
            selection,
            separator_before: separator_before.into(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSelectionPoint {
    pub member: ElementId,
    pub cursor: Cursor,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextGroupSelection {
    pub anchor: TextSelectionPoint,
    pub active: TextSelectionPoint,
}

#[derive(Default)]
struct State {
    members: Vec<TextSelectionMember>,
    indices: FxHashMap<ElementId, usize>,
    range: Option<TextGroupSelection>,
}
#[derive(Default)]
struct Group {
    state: RefCell<State>,
    generation: Cell<u64>,
    pending: RefCell<Option<Rc<Vec<Projection>>>>,
    commands: OnceCell<TextSelectionCommands>,
    pointer: Cell<pointer::PointerState>,
}
impl Drop for Group {
    fn drop(&mut self) {
        if let Some(commands) = self.commands.get_mut() {
            commands.copy.set_enabled(false);
            commands.select_all.set_enabled(false);
        }
        for member in &self.state.get_mut().members {
            member.selection.clear();
            member.selection.set_visible(false);
        }
        if let Some(pending) = self.pending.get_mut().take() {
            for projection in pending.iter() {
                projection.selection.clear();
                projection.selection.set_visible(false);
            }
        }
    }
}

/// A retained, clonable selection authority for one native document's current text members.
///
/// A host supplies ordered members from its real tree, updates membership after structural
/// changes and routes input to this model. It owns no pointer/keyboard registrations or focus
/// surface. Every member keeps its original buffer, glyph hit geometry and selection paint.
#[derive(Clone, Default)]
pub struct TextSelectionGroup(Rc<Group>);

#[derive(Clone, Copy)]
struct Ordered {
    first: usize,
    last: usize,
    low: Cursor,
    high: Cursor,
    forward: bool,
}
struct Projection {
    selection: TextSelectionHandle,
    range: TextSelection,
}
impl State {
    fn ordered(&self, range: TextGroupSelection) -> anyhow::Result<Ordered> {
        let endpoint = |point: TextSelectionPoint| -> anyhow::Result<usize> {
            let index = *self.indices.get(&point.member).ok_or_else(|| {
                anyhow::anyhow!("Text selection member {:?} is absent", point.member)
            })?;
            anyhow::ensure!(
                cursor_is_valid(&self.members[index].selection.buffer.borrow(), point.cursor),
                "Text selection cursor must address a live UTF-8 boundary"
            );
            Ok(index)
        };
        let a = endpoint(range.anchor)?;
        let b = endpoint(range.active)?;
        let forward =
            (a, cursor_position(range.anchor.cursor)) <= (b, cursor_position(range.active.cursor));
        Ok(if forward {
            Ordered {
                first: a,
                last: b,
                low: range.anchor.cursor,
                high: range.active.cursor,
                forward,
            }
        } else {
            Ordered {
                first: b,
                last: a,
                low: range.active.cursor,
                high: range.anchor.cursor,
                forward,
            }
        })
    }
    fn leaf_range(&self, index: usize, ordered: Option<Ordered>) -> TextSelection {
        let member = &self.members[index];
        ordered
            .filter(|o| index >= o.first && index <= o.last)
            .and_then(|o| {
                let end = selection_for_buffer(&member.selection.buffer.borrow()).active()?;
                let low = if index == o.first {
                    o.low
                } else {
                    Cursor::new(0, 0)
                };
                let high = if index == o.last { o.high } else { end };
                let (anchor, active) = if o.forward { (low, high) } else { (high, low) };
                Some(TextSelection::new(Some(anchor), Some(active)))
            })
            .unwrap_or_default()
    }
    fn project(&self, index: usize, ordered: Option<Ordered>) -> Projection {
        Projection {
            selection: self.members[index].selection.clone(),
            range: self.leaf_range(index, ordered),
        }
    }
    fn projections(
        &self,
        changed: impl IntoIterator<Item = usize>,
        ordered: Option<Ordered>,
    ) -> Vec<Projection> {
        changed
            .into_iter()
            .map(|i| self.project(i, ordered))
            .collect()
    }
}
impl TextSelectionGroup {
    /// Replace the authored membership atomically. Endpoints survive reordering only when
    /// their native buffers survive too. Removed members lose their old highlight.
    pub fn replace_members(&self, members: Vec<TextSelectionMember>) -> anyhow::Result<()> {
        let mut indices = FxHashMap::default();
        let mut buffers = HashSet::new();
        for (index, member) in members.iter().enumerate() {
            anyhow::ensure!(
                indices.insert(member.id, index).is_none(),
                "Repeated text selection member"
            );
            anyhow::ensure!(
                buffers.insert(Rc::as_ptr(&member.selection.buffer)),
                "A text buffer cannot occur twice in one selection group"
            );
        }
        let mut next = State {
            members,
            indices,
            range: None,
        };
        let (old, generation, projections) = {
            let mut current = self.0.state.borrow_mut();
            let unchanged = current.members.len() == next.members.len()
                && current.members.iter().zip(&next.members).all(|(a, b)| {
                    a.id == b.id
                        && a.separator_before == b.separator_before
                        && Rc::ptr_eq(&a.selection.buffer, &b.selection.buffer)
                });
            if unchanged {
                return Ok(());
            }
            next.range = current.range.filter(|r| {
                [r.anchor, r.active].iter().all(|p| {
                    current
                        .indices
                        .get(&p.member)
                        .zip(next.indices.get(&p.member))
                        .is_some_and(|(&old, &new)| {
                            Rc::ptr_eq(
                                &current.members[old].selection.buffer,
                                &next.members[new].selection.buffer,
                            )
                        })
                }) && next.ordered(*r).is_ok()
            });
            let ordered = next.range.and_then(|r| next.ordered(r).ok());
            // Retained members keep their selection unchanged. Only removed/replaced buffers
            // retire; clearing every old member replayed a false collapse/reselect sequence.
            let mut projections: Vec<_> = current
                .members
                .iter()
                .filter(|member| {
                    next.indices.get(&member.id).is_none_or(|&index| {
                        !Rc::ptr_eq(
                            &member.selection.buffer,
                            &next.members[index].selection.buffer,
                        )
                    })
                })
                .map(|member| Projection {
                    selection: member.selection.clone(),
                    range: TextSelection::default(),
                })
                .collect();
            projections.extend(next.projections(0..next.members.len(), ordered));
            let old = std::mem::replace(&mut *current, next);
            let generation = self.advance();
            (old, generation, projections)
        };
        // Drop every state borrow before notifying Text observers. A callback may replace
        // membership or the range; that newer transaction must cancel the remaining writes.
        drop(old);
        self.publish(generation, projections);
        Ok(())
    }
    pub fn range(&self) -> Option<TextGroupSelection> {
        self.0.state.borrow().range
    }
    pub fn set_range(&self, range: Option<TextGroupSelection>) -> anyhow::Result<()> {
        let (generation, projections) = {
            let mut state = self.0.state.borrow_mut();
            let ordered = range.map(|r| state.ordered(r)).transpose()?;
            if state.range == range {
                return Ok(());
            }
            let old = state.range.and_then(|r| state.ordered(r).ok());
            let projections = if old.is_none() && ordered.is_none() {
                state.projections(0..state.members.len(), None)
            } else {
                // Touch the old/new intervals, not every unrelated member between them.
                let prior = old.into_iter().flat_map(|o| o.first..=o.last);
                let next = ordered
                    .into_iter()
                    .flat_map(|o| o.first..=o.last)
                    .filter(|i| old.is_none_or(|o| *i < o.first || *i > o.last));
                state.projections(prior.chain(next), ordered)
            };
            state.range = range;
            (self.advance(), projections)
        };
        self.publish(generation, projections);
        Ok(())
    }
    pub fn clear(&self) {
        // None has no endpoint to validate, including after a source-text mutation.
        self.set_range(None)
            .expect("clearing a text group has no invalid endpoints");
    }
    pub fn extend_to(&self, active: TextSelectionPoint) -> anyhow::Result<()> {
        let anchor = self.range().map_or(active, |range| range.anchor);
        self.set_range(Some(TextGroupSelection { anchor, active }))
    }
    /// Hit the same prepared buffer/transform as native selection paint, without reshaping.
    pub fn point_at(
        &self,
        member: ElementId,
        x: f32,
        y: f32,
    ) -> anyhow::Result<Option<TextSelectionPoint>> {
        anyhow::ensure!(
            x.is_finite() && y.is_finite(),
            "Text selection hit coordinates must be finite"
        );
        let state = self.0.state.borrow();
        let index = *state
            .indices
            .get(&member)
            .ok_or_else(|| anyhow::anyhow!("Text selection member is absent"))?;
        Ok(state.members[index]
            .selection
            .hit(x, y)
            .map(|cursor| TextSelectionPoint { member, cursor }))
    }
    pub fn select_all(&self) -> anyhow::Result<()> {
        let range = self.0.state.borrow().whole_range();
        self.set_range(range)
    }
    /// Reconcile after source text changes. Invalid endpoints clear the group rather than
    /// manufacturing a different selection; valid endpoints refresh their leaf projections.
    pub fn reconcile(&self) {
        let pending = {
            let mut state = self.0.state.borrow_mut();
            let ordered = state.range.and_then(|r| state.ordered(r).ok());
            if state.range.is_none() && self.0.pending.borrow().is_none() {
                None
            } else {
                if ordered.is_none() {
                    state.range = None;
                }
                Some((
                    self.advance(),
                    state.projections(0..state.members.len(), ordered),
                ))
            }
        };
        if let Some((generation, projections)) = pending {
            self.publish(generation, projections);
        } else {
            // Source text can change before any selection exists. Painting is still a no-op,
            // but Select all must reflect the new document instead of staying disabled.
            self.refresh_commands(self.0.generation.get());
        }
    }
    pub fn selected_text(&self) -> Option<String> {
        let state = self.0.state.borrow();
        let range = state.range?;
        let ordered = state.ordered(range).ok()?;
        if ordered.first == ordered.last
            && cursor_position(ordered.low) == cursor_position(ordered.high)
        {
            return None;
        }
        let mut text = String::new();
        let mut preceding_text = false;
        for index in ordered.first..=ordered.last {
            let member = &state.members[index];
            if index > ordered.first {
                text.push_str(member.separator_before.text(preceding_text));
            }
            let range = state.leaf_range(index, Some(ordered));
            let fragment = (!member.selection.is_obscured())
                .then(|| selected_text(&member.selection.buffer.borrow(), range))
                .flatten();
            preceding_text = fragment.is_some();
            if let Some(fragment) = fragment {
                text.push_str(&fragment);
            }
        }
        (!text.is_empty()).then_some(text)
    }
    pub fn copy_to_clipboard(&self) -> anyhow::Result<bool> {
        let Some(text) = self.selected_text() else {
            return Ok(false);
        };
        crate::clipboard::set_text(text)?;
        Ok(true)
    }
    fn advance(&self) -> u64 {
        let generation = self.0.generation.get().wrapping_add(1);
        self.0.generation.set(generation);
        generation
    }
    fn publish(&self, generation: u64, mut projections: Vec<Projection>) {
        if self.0.generation.get() != generation {
            return;
        }
        let previous = self.0.pending.borrow_mut().take();
        if let Some(previous) = previous {
            // A nested transaction inherits unfinished leaf writes, including old members
            // outside its committed range. A generation check alone left those highlights behind.
            let current: HashSet<_> = projections
                .iter()
                .map(|p| Rc::as_ptr(&p.selection.buffer))
                .collect();
            projections.extend(
                previous
                    .iter()
                    .filter(|p| !current.contains(&Rc::as_ptr(&p.selection.buffer)))
                    .map(|p| Projection {
                        selection: p.selection.clone(),
                        range: TextSelection::default(),
                    }),
            );
        }
        let projections = Rc::new(projections);
        *self.0.pending.borrow_mut() = Some(projections.clone());
        for projection in projections.iter() {
            if self.0.generation.get() != generation {
                break;
            }
            projection.selection.set(projection.range);
            if self.0.generation.get() != generation {
                break;
            }
            projection
                .selection
                .set_visible(projection.range.anchor().is_some());
        }
        if self.0.generation.get() == generation {
            self.0.pending.borrow_mut().take();
            self.refresh_commands(generation);
        }
    }
}
