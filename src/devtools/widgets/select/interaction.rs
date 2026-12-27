use std::{cell::RefCell, rc::Rc, time::Instant};

use gfx_ui::{
    MotionPolicy,
    build::{BuildContext, ElementSetup, InteractionHandle, Widget},
    elements::{Rect, ScrollControllerY},
    ids::ElementId,
    input::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    interaction::component_event::ActivationSource,
    layout::StyleExt,
    scene::event_ctx::EventCtx,
    semantics::{SemanticBool, SemanticRole, SemanticTarget},
    var::{Derived, State, StateCell},
};

use super::{
    Select, SelectEvents, SelectHandler,
    behavior::{
        SelectKeyCommand, apply_select_selection, find_select_target, preferred_open_highlight,
        select_key_command,
    },
};
use crate::devtools::widgets::{
    dropdown::{DropdownEventArgs, DropdownItemArgs},
    dropdown_panel::{DropdownPanelState, DropdownTriggerMode, set_dropdown_open},
    linear_navigation::{PendingVerticalReveal, ensure_vertical_item_visible},
    typeahead::TypeaheadBuffer,
    visual_progress::VisualProgress,
};

#[derive(Clone)]
struct SelectRuntime {
    root: ElementId,
    open: StateCell<bool>,
    highlighted: StateCell<Option<usize>>,
    selected: StateCell<Option<usize>>,
    values: Rc<Vec<String>>,
    row_ids: Rc<Vec<ElementId>>,
    availability: Rc<Vec<InteractionHandle>>,
    on_select: Option<SelectHandler>,
    scroll: ScrollControllerY,
    panel: DropdownPanelState,
    pending_reveal: PendingVerticalReveal,
}

impl SelectRuntime {
    fn is_enabled(&self, index: usize) -> bool {
        self.availability
            .get(index)
            .is_some_and(InteractionHandle::is_enabled)
    }

    fn preferred_highlight(&self, selected: Option<usize>) -> Option<usize> {
        preferred_open_highlight(selected, self.availability.len(), |index| {
            self.is_enabled(index)
        })
    }

    fn set_open<E>(&self, ctx: &mut EventCtx<E>, open: bool) {
        set_dropdown_open(ctx, &self.open, self.root, open);
    }

    fn open_with_preferred<E>(&self, ctx: &mut EventCtx<E>) -> anyhow::Result<()> {
        let target = self.preferred_highlight(self.selected.get_val());
        self.highlighted.set_if_changed(target);
        self.pending_reveal.request(target);
        self.set_open(ctx, true);
        self.ensure_visible(ctx, target)
    }

    fn set_highlight<E>(&self, ctx: &mut EventCtx<E>, index: Option<usize>) -> anyhow::Result<()> {
        self.update_highlight(ctx, index);
        self.pending_reveal.request(index);
        self.ensure_visible(ctx, index)
    }

    fn update_highlight<E>(&self, ctx: &mut EventCtx<E>, index: Option<usize>) {
        if self.highlighted.get_val() != index {
            self.highlighted.set(index);
            // Custom rows are not required to bind a visual to highlight state, but the semantic
            // active descendant still needs a new published snapshot.
            ctx.request_redraw();
        }
    }

    fn ensure_visible<E>(&self, ctx: &mut EventCtx<E>, index: Option<usize>) -> anyhow::Result<()> {
        if let Some(index) = index.filter(|index| *index < self.row_ids.len()) {
            ensure_vertical_item_visible(
                ctx,
                self.row_ids[index],
                &self.scroll,
                self.panel.viewport_height(),
            )?;
        }
        Ok(())
    }

    fn commit<E>(&self, ctx: &mut EventCtx<E>, index: usize, close: bool) -> anyhow::Result<bool> {
        let Some(value) = apply_select_selection(
            index,
            &self.values,
            |index| self.is_enabled(index),
            &self.highlighted,
            &self.selected,
        ) else {
            return Ok(false);
        };
        if close {
            self.set_open(ctx, false);
        }
        if let Some(handler) = &self.on_select {
            handler(index, &value)?;
        }
        Ok(true)
    }
}

pub(super) fn wire_select_events<Row>(
    select: &mut Box<Select<Row>>,
    ctx: &mut BuildContext,
    events: SelectEvents<'_, Row>,
) -> gfx_ui::errors::Result<()>
where
    Row: Widget + ElementSetup + StyleExt + 'static,
{
    let SelectEvents {
        items,
        on_select,
        transition,
        hover,
        press,
        typeahead_timeout,
        pads,
        show_below,
    } = events;
    super::standard::bind_item_presentations(&items, &select.highlighted, &select.selected);
    let mut setups: Vec<DropdownItemArgs<'_, Row>> = Vec::with_capacity(items.len());
    let mut values = Vec::with_capacity(items.len());
    let mut labels = Vec::with_capacity(items.len());
    let mut search_texts = Vec::with_capacity(items.len());
    for item in items {
        setups.push(item.setup);
        values.push(item.value);
        labels.push(item.label);
        // Normalize once when descriptors are consumed; typeahead should not lowercase every row
        // on every key press.
        search_texts.push(item.typeahead_text.to_lowercase());
    }
    let values = Rc::new(values);
    let labels = Rc::new(labels);
    let search_texts = Rc::new(search_texts);

    select.dropdown.trigger.setup_events(ctx, ())?;
    select.dropdown.setup_events_with_mode(
        ctx,
        DropdownEventArgs {
            item_args: setups,
            transition,
            pads,
            show_below,
        },
        DropdownTriggerMode::Manual,
    )?;

    let mut availability = Vec::with_capacity(select.dropdown.items().len());
    for (index, row) in select.dropdown.items_mut().iter_mut().enumerate() {
        row.semantic_role(SemanticRole::ListBoxOption)
            .semantic_selected(SemanticBool::computed({
                let selected = select.selected.clone();
                move || selected.get_val() == Some(index)
            }));
        availability.push(row.interaction_handle());
    }
    let availability = Rc::new(availability);
    let row_ids = Rc::new(
        select
            .dropdown
            .items()
            .iter()
            .map(|row| row.id())
            .collect::<Vec<_>>(),
    );
    select.dropdown.bg.semantic_item_count(row_ids.len());

    bind_selected_text(select, labels.clone());
    select
        .dropdown
        .trigger
        .semantic_active_descendant(SemanticTarget::computed({
            let open = select.dropdown.show.clone();
            let highlighted = select.highlighted.clone();
            let row_ids = row_ids.clone();
            let availability = availability.clone();
            move || {
                active_descendant(open.get_val(), highlighted.get_val(), &row_ids, |index| {
                    availability
                        .get(index)
                        .is_some_and(InteractionHandle::is_enabled)
                })
            }
        }));

    let runtime = SelectRuntime {
        root: select.dropdown.trigger.id(),
        open: select.dropdown.show.clone(),
        highlighted: select.highlighted.clone(),
        selected: select.selected.clone(),
        values,
        row_ids,
        availability,
        on_select,
        scroll: select.dropdown.vertical_scroll_controller(),
        panel: select.dropdown.panel_state(),
        pending_reveal: PendingVerticalReveal::default(),
    };

    // Panel visibility and scrolling settle after the retained list receives its visible layout.
    let layout_runtime = runtime.clone();
    select
        .dropdown
        .list_mut()
        .on_layout_update(ctx, move |ctx| {
            if layout_runtime.open.get_val() {
                let target = layout_runtime
                    .pending_reveal
                    .take_for_layout(true)
                    .filter(|index| layout_runtime.is_enabled(*index));
                if target.is_some() {
                    layout_runtime.ensure_visible(ctx, target)?;
                }
            } else {
                layout_runtime.pending_reveal.take_for_layout(false);
            }
            Ok(())
        });

    for (index, row) in select.dropdown.items_mut().iter_mut().enumerate() {
        let hover_runtime = runtime.clone();
        row.on_hovered(ctx, move |ctx| {
            // Pointer movement must not mutate scroll position. Keyboard navigation and opening
            // restoration use `set_highlight`, which additionally keeps their target visible.
            hover_runtime.update_highlight(ctx, Some(index));
            Ok(())
        });

        let activate_runtime = runtime.clone();
        row.on_activated_preserving_focus(ctx, move |ctx| {
            activate_runtime.commit(ctx, index, true)?;
            Ok(())
        });
    }

    let trigger_enabled = select.dropdown.trigger.enabled_state().clone();
    install_trigger_feedback(
        ctx,
        &mut select.dropdown.trigger.bg,
        &trigger_enabled,
        &select.focused,
        &select.hover_progress,
        &select.press_progress,
        hover,
        press,
    );

    let activation_runtime = runtime.clone();
    select.dropdown.trigger.on_activated(ctx, move |ctx| {
        match ctx.event.source {
            ActivationSource::Keyboard => {
                if activation_runtime.open.get_val() {
                    if let Some(index) = activation_runtime.highlighted.get_val() {
                        activation_runtime.commit(ctx, index, true)?;
                    } else {
                        activation_runtime.set_open(ctx, false);
                    }
                } else {
                    activation_runtime.open_with_preferred(ctx)?;
                }
            }
            ActivationSource::Pointer { .. } | ActivationSource::Accessibility => {
                if activation_runtime.open.get_val() {
                    activation_runtime.set_open(ctx, false);
                } else {
                    activation_runtime.open_with_preferred(ctx)?;
                }
            }
            _ => {}
        }
        Ok(())
    });

    let keyboard_runtime = runtime.clone();
    let typeahead = Rc::new(RefCell::new(TypeaheadBuffer::default()));
    let reset_typeahead = typeahead.clone();
    select.typeahead_watch = select.dropdown.show.watch(move |open| {
        if !open {
            // Closing defines a new interaction session even if the user reopens before timeout.
            reset_typeahead.borrow_mut().reset();
        }
    });
    select
        .dropdown
        .trigger
        .on_keyboard_input(ctx, move |ctx, modifiers| {
            match select_key_command(&ctx.event, modifiers) {
                Some(SelectKeyCommand::Move(movement)) => {
                    let was_open = keyboard_runtime.open.get_val();
                    let current = if was_open {
                        keyboard_runtime.highlighted.get_val()
                    } else {
                        keyboard_runtime
                            .selected
                            .get_val()
                            .filter(|index| keyboard_runtime.is_enabled(*index))
                    };
                    let target = find_select_target(
                        movement,
                        current,
                        keyboard_runtime.availability.len(),
                        |index| keyboard_runtime.is_enabled(index),
                    );
                    if !was_open {
                        keyboard_runtime.set_open(ctx, true);
                    }
                    keyboard_runtime.set_highlight(ctx, target)?;
                }
                Some(SelectKeyCommand::Typeahead(text)) => {
                    let current = if keyboard_runtime.open.get_val() {
                        keyboard_runtime.highlighted.get_val()
                    } else {
                        keyboard_runtime.selected.get_val()
                    };
                    let target = typeahead.borrow_mut().find(
                        &text,
                        Instant::now(),
                        typeahead_timeout,
                        current,
                        &search_texts,
                        |index| keyboard_runtime.is_enabled(index),
                    );
                    if keyboard_runtime.open.get_val() {
                        // An unmatched search is not navigation; preserve the option the user can
                        // still commit instead of silently clearing active-descendant state.
                        if target.is_some() {
                            keyboard_runtime.set_highlight(ctx, target)?;
                        }
                    } else if let Some(index) = target {
                        keyboard_runtime.commit(ctx, index, false)?;
                    }
                }
                None => {}
            }
            Ok(())
        });

    let blur_runtime = runtime;
    select.dropdown.trigger.on_blurred(ctx, move |ctx| {
        if blur_runtime.open.get_val() {
            blur_runtime.set_open(ctx, false);
        }
        Ok(())
    });
    Ok(())
}

fn bind_selected_text<Row>(select: &Select<Row>, labels: Rc<Vec<String>>)
where
    Row: Widget + ElementSetup + StyleExt + 'static,
{
    bind_display_label(
        &select.display_label,
        &select.selected,
        &select.placeholder,
        labels.clone(),
    );
    select.semantic_value.clear_bindings();
    select.semantic_value.bind_cell(&select.selected, {
        let labels = labels.clone();
        move |selected| {
            selected
                .and_then(|index| labels.get(index).cloned())
                .unwrap_or_default()
        }
    });
    select.has_selection.clear_bindings();
    select
        .has_selection
        .bind_cell(&select.selected, move |selected| {
            selected.is_some_and(|index| index < labels.len())
        });
}

fn bind_display_label(
    output: &Derived<String>,
    selected: &StateCell<Option<usize>>,
    placeholder: &State<String>,
    labels: Rc<Vec<String>>,
) {
    output.clear_bindings();
    output.bind_cell(selected, {
        let labels = labels.clone();
        let placeholder = placeholder.clone();
        move |selected| selected_label(selected, &labels, &placeholder.get_ref())
    });
    output.bind_state(placeholder, {
        let selected = selected.clone();
        move |placeholder| selected_label(selected.get_val(), &labels, placeholder)
    });
}

fn selected_label(selected: Option<usize>, labels: &[String], placeholder: &str) -> String {
    selected
        .and_then(|index| labels.get(index).cloned())
        .unwrap_or_else(|| placeholder.to_owned())
}

fn active_descendant(
    open: bool,
    highlighted: Option<usize>,
    row_ids: &[ElementId],
    is_enabled: impl Fn(usize) -> bool,
) -> Option<ElementId> {
    if !open {
        return None;
    }
    highlighted.and_then(|index| row_ids.get(index).copied().filter(|_| is_enabled(index)))
}

#[allow(clippy::too_many_arguments)]
fn install_trigger_feedback(
    ctx: &mut BuildContext,
    target: &mut Box<Rect>,
    enabled: &StateCell<bool>,
    focused: &StateCell<bool>,
    hover_progress: &StateCell<f32>,
    press_progress: &StateCell<f32>,
    hover_transition: Option<MotionPolicy>,
    press_transition: Option<MotionPolicy>,
) {
    target.cursor_icon(CursorIcon::Pointer);
    let hover = VisualProgress::new(ctx, target.as_mut(), hover_progress, hover_transition);
    let press = VisualProgress::new(ctx, target.as_mut(), press_progress, press_transition);

    if hover.is_present() {
        target.on_hovered(ctx, {
            let enabled = enabled.clone();
            let hover = hover.clone();
            move |ctx| {
                if enabled.get_val() {
                    hover.forward(ctx);
                }
                Ok(())
            }
        });
    }
    if hover.is_present() || press.is_present() {
        target.on_hovered_out(ctx, {
            let hover = hover.clone();
            let press = press.clone();
            move |ctx| {
                hover.backward(ctx);
                press.backward(ctx);
                Ok(())
            }
        });
    }
    if press.is_present() {
        target.on_mouse_down(ctx, MouseButton::Left, {
            let enabled = enabled.clone();
            let press = press.clone();
            move |ctx| {
                if enabled.get_val() {
                    press.forward(ctx);
                }
                Ok(())
            }
        });
        target.on_mouse_up(ctx, MouseButton::Left, {
            let press = press.clone();
            move |ctx| {
                press.backward(ctx);
                Ok(())
            }
        });
        target.on_keyboard_input(ctx, {
            let enabled = enabled.clone();
            let press = press.clone();
            move |ctx, _| {
                if !ctx.event.repeat
                    && matches!(
                        ctx.event.logical_key,
                        Key::Named(NamedKey::Enter | NamedKey::Space)
                    )
                {
                    match ctx.event.state {
                        ElementState::Pressed if enabled.get_val() => press.forward(ctx),
                        ElementState::Released => press.backward(ctx),
                        ElementState::Pressed => {}
                    }
                }
                Ok(())
            }
        });
    }

    target.on_focused(ctx, {
        let focused = focused.clone();
        move |_| {
            focused.set_if_changed(true);
            Ok(())
        }
    });
    target.on_blurred(ctx, {
        let focused = focused.clone();
        move |ctx| {
            focused.set_if_changed(false);
            press.backward(ctx);
            Ok(())
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_updates_remain_reactive_after_event_binding() {
        let selected = StateCell::new(None);
        let placeholder = State::new("Choose".to_owned());
        let output = Derived::new(String::new());
        bind_display_label(
            &output,
            &selected,
            &placeholder,
            Rc::new(vec!["First".to_owned()]),
        );

        placeholder.set("Mixed".to_owned());
        assert_eq!(output.get().as_str(), "Mixed");
        selected.set(Some(0));
        placeholder.set("Choose".to_owned());
        assert_eq!(output.get().as_str(), "First");
        selected.set(None);
        assert_eq!(output.get().as_str(), "Choose");
    }

    #[test]
    fn computed_active_descendant_requires_open_enabled_in_bounds_option() {
        let open = StateCell::new(true);
        let highlighted = StateCell::new(Some(1));
        let rows = [ElementId::new(1), ElementId::new(2)];
        let enabled = [true, false];
        let target = || {
            active_descendant(open.get_val(), highlighted.get_val(), &rows, |index| {
                enabled[index]
            })
        };

        assert_eq!(target(), None);
        highlighted.set(Some(0));
        assert_eq!(target(), Some(rows[0]));
        open.set(false);
        assert_eq!(target(), None);
    }
}
