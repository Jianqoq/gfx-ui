use gfx_ui::{Color, var::DerivedCell};

/// Bind one color token from a reactive `Copy` palette.
pub(crate) fn bind_palette_color<P: Copy + 'static>(
    output: &DerivedCell<Color>,
    palette: &DerivedCell<P>,
    pick: fn(P) -> Color,
) {
    output.clear_bindings();
    // bind_cell installs and initializes the computation; a preceding set notifies twice.
    output.bind_cell(palette.as_state(), pick);
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    #[test]
    fn palette_binding_publishes_once_and_retires_the_previous_source() {
        let first = DerivedCell::new(Color::RED);
        let second = DerivedCell::new(Color::BLUE);
        let output = DerivedCell::new(Color::BLACK);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let observed = seen.clone();
        let _watch = output.watch(move |value| observed.borrow_mut().push(value));

        bind_palette_color(&output, &first, |color| color);
        first.set(Color::GREEN);
        bind_palette_color(&output, &second, |color| color);
        first.set(Color::RED);
        second.set(Color::WHITE);

        assert_eq!(
            *seen.borrow(),
            [Color::RED, Color::GREEN, Color::BLUE, Color::WHITE]
        );
    }
}
