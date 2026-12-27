use std::{cell::Cell, rc::Rc};

use crate::{
    ids::ElementId,
    utils::flags::flag::Flag,
    var::{VarArg, VarCellArg, Variable, VariableCell},
};

/// Apply an element property argument for `Copy` values.
///
/// Element setters such as `Rect::color(...)` accept either:
///
/// - a plain value, e.g. `Color::BLACK`;
/// - a state source, e.g. `&theme.bg_primary`.
///
/// This helper centralizes the behavior for both cases:
///
/// - mark the element dirty immediately, so the current assignment is rendered;
/// - if the argument is a plain value, store it and remove any previous state
///   subscription owned by this property;
/// - if the argument is a state source, rebind the property to that source and
///   subscribe the element dirty flag to future updates.
pub fn handle_cell_arg<'a, T: Copy + 'a>(
    id: ElementId,
    field: &mut VariableCell<T>,
    flag: Rc<Cell<Flag>>,
    redraw_signal: Rc<Cell<bool>>,
    dirty_flag: Flag,
    arg: impl Into<VarCellArg<'a, T>>,
) {
    let arg: VarCellArg<'a, T> = arg.into();
    match arg {
        VarCellArg::Value(value) => {
            mark_dirty(&flag, dirty_flag);
            field.set_value(value);
            redraw_signal.set(true);
        }
        VarCellArg::State(state_cell) => {
            mark_dirty(&flag, dirty_flag);
            redraw_signal.set(true);
            field.bind_state(state_cell, id, flag, redraw_signal, dirty_flag);
        }
    }
}

pub fn handle_cell_arg_if_changed<'a, T: Copy + 'a + PartialEq>(
    id: ElementId,
    field: &mut VariableCell<T>,
    flag: Rc<Cell<Flag>>,
    redraw_signal: Rc<Cell<bool>>,
    dirty_flag: Flag,
    arg: impl Into<VarCellArg<'a, T>>,
) {
    let arg: VarCellArg<'a, T> = arg.into();
    match arg {
        VarCellArg::Value(value) => {
            if field.get() != value {
                mark_dirty(&flag, dirty_flag);
                field.set_value(value);
                redraw_signal.set(true);
            }
        }
        VarCellArg::State(state_cell) => {
            if field.get() != state_cell.get_val() {
                mark_dirty(&flag, dirty_flag);
                redraw_signal.set(true);
            }
            field.bind_state(state_cell, id, flag, redraw_signal, dirty_flag);
        }
    }
}

/// Apply an element property argument for non-`Copy` values.
///
/// This is the `RefCell` equivalent of [`handle_cell_arg`]. It is used for
/// properties such as text content, where the value is borrowed instead of
/// copied.
pub fn handle_arg<'a, T: 'a>(
    id: ElementId,
    field: &mut Variable<T>,
    flag: Rc<Cell<Flag>>,
    redraw_signal: Rc<Cell<bool>>,
    dirty_flag: Flag,
    arg: impl Into<VarArg<'a, T>>,
) {
    let arg: VarArg<'a, T> = arg.into();
    match arg {
        VarArg::Value(value) => {
            mark_dirty(&flag, dirty_flag);
            field.set_value(value);
            redraw_signal.set(true);
        }
        VarArg::State(state_cell) => {
            mark_dirty(&flag, dirty_flag);
            redraw_signal.set(true);
            field.bind_state(state_cell, id, flag, redraw_signal, dirty_flag);
        }
        VarArg::StateVal(derived) => {
            mark_dirty(&flag, dirty_flag);
            redraw_signal.set(true);
            field.bind_derived(derived, id, flag, redraw_signal, dirty_flag);
        }
    }
}

/// Add one dirty bit to an element's shared dirty flag.
pub(crate) fn mark_dirty(flag: &Rc<Cell<Flag>>, dirty_flag: Flag) {
    let mut tmp = flag.get();
    tmp.add(dirty_flag);
    flag.set(tmp);
}
