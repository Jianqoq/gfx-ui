//! A primary-pointer transaction changes one group range; native hosts own event routing/policy.
use super::{
    Ordered, State, TextGroupSelection, TextSelectionGroup, TextSelectionPoint, cursor_position,
};
use crate::{
    elements::text::selection::{
        PointerClickKind, PointerClickSequence, PointerPress, TextSelectionHandle,
        selection_for_line,
    },
    ids::ElementId,
    input::ModifiersState,
};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Granularity {
    Character,
    Word,
    Line,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    Selecting {
        origin: TextGroupSelection,
        granularity: Granularity,
        generation: u64,
    },
    AwaitRelease {
        position: (f32, f32),
        generation: u64,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PointerState {
    epoch: u64,
    clicks: PointerClickSequence,
    member: Option<ElementId>,
    gesture: Option<Gesture>,
}

impl TextGroupSelection {
    fn collapsed(point: TextSelectionPoint) -> Self {
        Self {
            anchor: point,
            active: point,
        }
    }
}

impl Ordered {
    fn start(self) -> (usize, (usize, usize)) {
        (self.first, cursor_position(self.low))
    }

    fn end(self) -> (usize, (usize, usize)) {
        (self.last, cursor_position(self.high))
    }
}

impl State {
    fn member_slice(
        &self,
        first: ElementId,
        last: ElementId,
    ) -> Option<&[super::TextSelectionMember]> {
        let first = *self.indices.get(&first)?;
        let last = *self.indices.get(&last)?;
        self.members.get(first..=last)
    }
}

impl TextSelectionGroup {
    /// Whether a native text owner belongs to this group's current authored membership.
    pub fn contains_member(&self, member: ElementId) -> bool {
        self.0.state.borrow().indices.contains_key(&member)
    }

    pub(in crate::elements::text::selection) fn full_members(
        &self,
        first: ElementId,
        last: ElementId,
    ) -> Option<TextGroupSelection> {
        let state = self.0.state.borrow();
        State::range_for_members(state.member_slice(first, last)?)
    }

    pub(in crate::elements::text::selection) fn nearest_member(
        &self,
        first: ElementId,
        last: ElementId,
        position: (f32, f32),
        admits: impl Fn(ElementId) -> bool,
    ) -> Option<ElementId> {
        self.0
            .state
            .borrow()
            .member_slice(first, last)?
            .iter()
            .filter(|member| admits(member.id))
            .filter_map(|member| {
                Some((
                    member.id,
                    member.selection.squared_distance_to_hit_caret(position)?,
                ))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// Begin a primary text-selection press on a prepared native member.
    ///
    /// The host must apply its real selection policy before calling this method. It does not
    /// infer HTML tags, start native DnD, acquire focus or install event handlers. Shift retains
    /// the current anchor; repeated presses reuse the native word/line rules.
    pub fn pointer_pressed(
        &self,
        member: ElementId,
        x: f32,
        y: f32,
        modifiers: ModifiersState,
    ) -> anyhow::Result<bool> {
        self.pointer_pressed_with_extent(member, x, y, modifiers, None)
    }

    pub(in crate::elements::text::selection) fn pointer_pressed_with_extent(
        &self,
        member: ElementId,
        x: f32,
        y: f32,
        modifiers: ModifiersState,
        extent: Option<TextGroupSelection>,
    ) -> anyhow::Result<bool> {
        self.pointer_pressed_at(
            member,
            PointerPress {
                at: Instant::now(),
                x,
                y,
            },
            modifiers,
            extent,
        )
    }

    pub(super) fn pointer_pressed_at(
        &self,
        member: ElementId,
        press: PointerPress,
        modifiers: ModifiersState,
        extent: Option<TextGroupSelection>,
    ) -> anyhow::Result<bool> {
        let (handle, point) = self.pointer_hit(member, press.x, press.y)?;
        let Some(point) = point else {
            self.pointer_cancelled();
            return Ok(false);
        };
        let before = self.0.pointer.get();
        let epoch = before.epoch.wrapping_add(1);
        self.0.pointer.set(PointerState {
            epoch,
            gesture: None,
            ..before
        });
        let generation = self.0.generation.get();
        let previous = self.range();
        let mut clicks = if before.member == Some(member) {
            before.clicks
        } else {
            PointerClickSequence::default()
        };
        let click = clicks.advance(press);
        let mut extent = extent;
        if let (Some(scope), Some(previous)) = (extent, previous) {
            let state = self.0.state.borrow();
            let selected = state.ordered(previous)?;
            if modifiers.shift_key() {
                // Expanding beyond the prior range uses the scope edge. Inside the
                // prior range the real glyph is eligible to trim the selection.
                let bounds = state.ordered(scope)?;
                let point = if bounds.start() < selected.start() {
                    scope.anchor
                } else if bounds.end() > selected.end() {
                    scope.active
                } else {
                    point
                };
                extent = Some(TextGroupSelection::collapsed(point));
            } else if click == PointerClickKind::Single {
                let hit = state.ordered(TextGroupSelection::collapsed(point))?.start();
                if selected.start() < selected.end()
                    && selected.start() <= hit
                    && hit <= selected.end()
                {
                    // Keep the existing range on press so moving an already selected
                    // label cannot restart selection. Only its stationary release clears it.
                    self.0.pointer.set(PointerState {
                        epoch,
                        clicks,
                        member: Some(member),
                        gesture: Some(Gesture::AwaitRelease {
                            position: (press.x, press.y),
                            generation,
                        }),
                    });
                    return Ok(true);
                }
            }
        }
        let granularity = match click {
            PointerClickKind::Single => Granularity::Character,
            PointerClickKind::Double => Granularity::Word,
            PointerClickKind::Triple => Granularity::Line,
        };
        let Some(target) = target_range(&handle, point, granularity, extent)? else {
            self.pointer_cancelled();
            return Ok(false);
        };
        if self.0.pointer.get().epoch != epoch || self.0.generation.get() != generation {
            return Ok(false);
        }
        let origin = if modifiers.shift_key() {
            previous.map_or(target, |range| TextGroupSelection::collapsed(range.anchor))
        } else {
            target
        };
        let range = self.pointer_extent(origin, target)?;
        let expected = generation.wrapping_add(u64::from(previous != Some(range)));
        self.set_range(Some(range))?;
        if self.0.pointer.get().epoch != epoch || self.0.generation.get() != expected {
            return Ok(false);
        }
        self.0.pointer.set(PointerState {
            epoch,
            clicks,
            member: Some(member),
            gesture: Some(Gesture::Selecting {
                origin,
                granularity,
                generation: expected,
            }),
        });
        Ok(true)
    }

    /// Extend a live primary gesture to a prepared native member. Character/word/line
    /// granularity survives crossing buffers; a programmatic range/member update supersedes it.
    /// Returns false when no current gesture can consume this hit.
    pub fn pointer_moved(&self, member: ElementId, x: f32, y: f32) -> anyhow::Result<bool> {
        self.pointer_moved_with_extent(member, x, y, None)
    }

    pub(in crate::elements::text::selection) fn pointer_moved_with_extent(
        &self,
        member: ElementId,
        x: f32,
        y: f32,
        extent: Option<TextGroupSelection>,
    ) -> anyhow::Result<bool> {
        let before = self.0.pointer.get();
        let (origin, granularity, generation) = match before.gesture {
            None => return Ok(false),
            Some(Gesture::AwaitRelease {
                position,
                generation,
            }) => {
                if (x, y) != position || self.0.generation.get() != generation {
                    self.pointer_cancelled();
                }
                return Ok(false);
            }
            Some(Gesture::Selecting {
                origin,
                granularity,
                generation,
            }) => (origin, granularity, generation),
        };
        if self.0.generation.get() != generation {
            self.pointer_cancelled();
            return Ok(false);
        }
        let (handle, point) = self.pointer_hit(member, x, y)?;
        let Some(point) = point else {
            return Ok(false);
        };
        let epoch = before.epoch.wrapping_add(1);
        self.0.pointer.set(PointerState { epoch, ..before });
        let Some(target) = target_range(&handle, point, granularity, extent)? else {
            self.pointer_cancelled();
            return Ok(false);
        };
        if self.0.pointer.get().epoch != epoch || self.0.generation.get() != generation {
            return Ok(false);
        }
        let range = self.pointer_extent(origin, target)?;
        let changed = self.range() != Some(range);
        let expected = generation.wrapping_add(u64::from(changed));
        self.set_range(Some(range))?;
        // Leaf/command observers may cancel or replace this transaction while it publishes.
        // Never resurrect that old gesture after their callbacks return.
        if self.0.pointer.get().epoch == epoch && self.0.generation.get() == expected {
            self.0.pointer.set(PointerState {
                clicks: if changed || before.clicks.exceeds_press_slop(x, y) {
                    PointerClickSequence::default()
                } else {
                    before.clicks
                },
                gesture: Some(Gesture::Selecting {
                    origin,
                    granularity,
                    generation: expected,
                }),
                epoch,
                ..before
            });
        }
        Ok(true)
    }

    /// End the real primary release while retaining the native repeated-click sequence.
    pub fn pointer_released(&self) {
        let state = self.0.pointer.get();
        self.0.pointer.set(PointerState {
            epoch: state.epoch.wrapping_add(1),
            gesture: None,
            ..state
        });
    }

    pub(in crate::elements::text::selection) fn pointer_released_at(
        &self,
        position: (f32, f32),
    ) -> anyhow::Result<()> {
        let gesture = self.0.pointer.get().gesture;
        self.pointer_released();
        if let Some(Gesture::AwaitRelease {
            position: previous,
            generation,
        }) = gesture
            && previous == position
            && generation == self.0.generation.get()
        {
            self.set_range(None)?;
        }
        Ok(())
    }

    /// Retire an interrupted pointer transaction without discarding its selected text.
    pub fn pointer_cancelled(&self) {
        self.0.pointer.set(PointerState {
            epoch: self.0.pointer.get().epoch.wrapping_add(1),
            ..Default::default()
        });
    }

    fn pointer_hit(
        &self,
        member: ElementId,
        x: f32,
        y: f32,
    ) -> anyhow::Result<(TextSelectionHandle, Option<TextSelectionPoint>)> {
        anyhow::ensure!(
            x.is_finite() && y.is_finite(),
            "Text selection pointer coordinates must be finite"
        );
        let state = self.0.state.borrow();
        let index = state
            .indices
            .get(&member)
            .ok_or_else(|| anyhow::anyhow!("Text selection pointer member is absent"))?;
        let handle = state.members[*index].selection.clone();
        let point = handle
            .hit(x, y)
            .map(|cursor| TextSelectionPoint { member, cursor });
        Ok((handle, point))
    }

    fn pointer_extent(
        &self,
        origin: TextGroupSelection,
        target: TextGroupSelection,
    ) -> anyhow::Result<TextGroupSelection> {
        let state = self.0.state.borrow();
        let forward = state
            .ordered(TextGroupSelection {
                anchor: origin.anchor,
                active: target.anchor,
            })?
            .forward;
        Ok(TextGroupSelection {
            anchor: if forward {
                origin.anchor
            } else {
                origin.active
            },
            active: if forward {
                target.active
            } else {
                target.anchor
            },
        })
    }
}
fn target_range(
    handle: &TextSelectionHandle,
    point: TextSelectionPoint,
    granularity: Granularity,
    extent: Option<TextGroupSelection>,
) -> anyhow::Result<Option<TextGroupSelection>> {
    if extent.is_some() {
        return Ok(extent);
    }
    let selection = match granularity {
        Granularity::Character => return Ok(Some(TextGroupSelection::collapsed(point))),
        Granularity::Word => match handle.selection_for_word_segment(point.cursor)? {
            Some(selection) => selection,
            None => return Ok(None),
        },
        Granularity::Line => selection_for_line(&handle.buffer.borrow(), point.cursor),
    };
    Ok(Some(TextGroupSelection {
        anchor: TextSelectionPoint {
            member: point.member,
            cursor: selection.anchor().unwrap_or(point.cursor),
        },
        active: TextSelectionPoint {
            member: point.member,
            cursor: selection.active().unwrap_or(point.cursor),
        },
    }))
}
