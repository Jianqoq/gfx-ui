use crate::{
    build::Widget,
    elements::build::WidgetInit,
    input::MouseButton,
    interaction::{PointerDevice, keyboard::input::KeyInput},
    utils::async_executor::AsyncExecutor,
    window::{input_dispatch, window::WindowState},
};

use super::super::gesture::drag_position;

pub(super) fn click<W: Widget + WidgetInit + input_dispatch::PointerWidget + 'static>(
    state: &mut WindowState<W>,
    position: (f32, f32),
    button: MouseButton,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    input_dispatch::pointer_move(&mut state.ui, &state.window, position, async_executor)?;
    if let Err(error) = input_dispatch::pointer_down(
        &mut state.ui,
        &state.window,
        position,
        button,
        state.modifiers_state,
        PointerDevice::Mouse,
        async_executor,
    ) {
        return Err(crate::errors::TeardownErrors::with_cleanup(
            error.into(),
            cancel_pointer_press(state, button, async_executor),
        ));
    }
    input_dispatch::pointer_up(
        &mut state.ui,
        &state.window,
        position,
        button,
        state.modifiers_state,
        PointerDevice::Mouse,
        async_executor,
    )?;
    Ok(())
}

pub(super) fn drag<W: Widget + WidgetInit + input_dispatch::PointerWidget + 'static>(
    state: &mut WindowState<W>,
    from: (f32, f32),
    to: (f32, f32),
    steps: usize,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    input_dispatch::pointer_move(&mut state.ui, &state.window, from, async_executor)?;
    if let Err(error) = input_dispatch::pointer_down(
        &mut state.ui,
        &state.window,
        from,
        MouseButton::Left,
        state.modifiers_state,
        PointerDevice::Mouse,
        async_executor,
    ) {
        return Err(crate::errors::TeardownErrors::with_cleanup(
            error.into(),
            cancel_pointer_press(state, MouseButton::Left, async_executor),
        ));
    }
    for step in 1..=steps {
        let position = drag_position(from, to, step, steps).map_err(anyhow::Error::new)?;
        if let Err(error) =
            input_dispatch::pointer_move(&mut state.ui, &state.window, position, async_executor)
        {
            return Err(crate::errors::TeardownErrors::with_cleanup(
                error.into(),
                cancel_pointer_press(state, MouseButton::Left, async_executor),
            ));
        }
    }
    input_dispatch::pointer_up(
        &mut state.ui,
        &state.window,
        to,
        MouseButton::Left,
        state.modifiers_state,
        PointerDevice::Mouse,
        async_executor,
    )?;
    Ok(())
}

pub(super) fn press_key<W: Widget + WidgetInit + 'static>(
    state: &mut WindowState<W>,
    pressed: KeyInput,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    let released = pressed.released_version();
    if let Err(error) = input_dispatch::keyboard(
        &mut state.ui,
        &state.window,
        pressed,
        state.modifiers_state,
        async_executor,
    ) {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(Err::<(), _>(error));
        errors.record(input_dispatch::cancel_keyboard_press(
            &mut state.ui,
            &state.window,
        ));
        return errors.finish_anyhow();
    }
    input_dispatch::keyboard(
        &mut state.ui,
        &state.window,
        released,
        state.modifiers_state,
        async_executor,
    )
}

fn cancel_pointer_press<W: Widget>(
    state: &mut WindowState<W>,
    button: MouseButton,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    input_dispatch::cancel_mouse_press(&mut state.ui, &state.window, button, async_executor)
        .map(|_| ())
        .map_err(anyhow::Error::from)
}
