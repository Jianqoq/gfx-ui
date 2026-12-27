//! Shared command state reads the logical range; it never materializes text during pointer updates.
use super::{
    State, TextGroupSelection, TextSelectionGroup, TextSelectionMember, TextSelectionPoint,
};
use crate::{
    Command,
    elements::text::selection::{TextSelectionCommands, primary_shortcut, selection_for_buffer},
};
use cosmic_text::Cursor;
use std::rc::Rc;

impl State {
    pub(super) fn whole_range(&self) -> Option<TextGroupSelection> {
        Self::range_for_members(&self.members)
    }

    pub(super) fn range_for_members(members: &[TextSelectionMember]) -> Option<TextGroupSelection> {
        let first = members
            .iter()
            .find(|m| !m.selection.buffer.borrow().lines.is_empty())?;
        let last = members
            .iter()
            .rev()
            .find(|m| !m.selection.buffer.borrow().lines.is_empty())?;
        Some(TextGroupSelection {
            anchor: TextSelectionPoint {
                member: first.id,
                cursor: Cursor::new(0, 0),
            },
            active: TextSelectionPoint {
                member: last.id,
                cursor: selection_for_buffer(&last.selection.buffer.borrow()).active()?,
            },
        })
    }

    fn contains_text(&self, range: Option<TextGroupSelection>) -> bool {
        let Some(ordered) = range.and_then(|range| self.ordered(range).ok()) else {
            return false;
        };
        // An AfterText boundary cannot add content without a contributing source fragment;
        // that fragment already makes the range nonempty. Literal boundaries can stand alone.
        (ordered.first..=ordered.last).any(|index| {
            self.leaf_range(index, Some(ordered)).has_range()
                || (index > ordered.first
                    && !self.members[index].separator_before.text(false).is_empty())
        })
    }
}

impl TextSelectionGroup {
    /// Whether the current logical selection contains source text or a rendered separator.
    /// This query allocates no String and uses the same boundary semantics as copying.
    pub fn has_selection(&self) -> bool {
        let state = self.0.state.borrow();
        state.contains_text(state.range)
    }

    /// Lazily create one stable Copy / Select all command pair for this document selection.
    /// Register these with BuildContext::register_fallback_command at the real document root.
    /// They do not introduce focus, pointer input or a new text buffer.
    pub fn commands(&self) -> TextSelectionCommands {
        self.0
            .commands
            .get_or_init(|| {
                let weak = Rc::downgrade(&self.0);
                let copy = Command::new(TextSelectionCommands::COPY_ID, "Copy", move |ctx| {
                    if let Some(group) = weak.upgrade() {
                        TextSelectionGroup(group).copy_to_clipboard()?;
                        ctx.request_redraw();
                    }
                    Ok(())
                })
                .shortcut(primary_shortcut("c"));
                let weak = Rc::downgrade(&self.0);
                let select_all = Command::new(
                    TextSelectionCommands::SELECT_ALL_ID,
                    "Select all",
                    move |ctx| {
                        if let Some(group) = weak.upgrade() {
                            TextSelectionGroup(group).select_all()?;
                            ctx.request_redraw();
                        }
                        Ok(())
                    },
                )
                .shortcut(primary_shortcut("a"));
                let state = self.0.state.borrow();
                copy.set_enabled(state.contains_text(state.range));
                select_all.set_enabled(state.contains_text(state.whole_range()));
                TextSelectionCommands { copy, select_all }
            })
            .clone()
    }

    pub(super) fn refresh_commands(&self, generation: u64) {
        let Some(commands) = self.0.commands.get() else {
            return;
        };
        let (copy, all) = {
            let state = self.0.state.borrow();
            (
                state.contains_text(state.range),
                state.contains_text(state.whole_range()),
            )
        };
        commands.copy.set_enabled(copy);
        // Command-state observers can replace the range/membership too. Never publish a
        // second stale flag after such a nested transaction.
        if self.0.generation.get() == generation {
            commands.select_all.set_enabled(all);
        }
    }
}
