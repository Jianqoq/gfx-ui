use gfx_ui::{
    Brush,
    lib::cosmic_text::{Attrs, Buffer, Shaping},
    semantics::AutomationValue,
    var::{Derived, DerivedCell, State},
};

use super::InputChangeHandler;

fn display_text_value(value: &State<String>, placeholder: &State<String>) -> String {
    let value = value.get_ref();
    if value.is_empty() {
        placeholder.get_ref().clone()
    } else {
        value.clone()
    }
}

pub(super) fn derive_display_text(
    value: &State<String>,
    placeholder: &State<String>,
) -> Derived<String> {
    let display_text = Derived::new(display_text_value(value, placeholder));
    display_text.bind_state(value, {
        let value = value.clone();
        let placeholder = placeholder.clone();
        move |_| display_text_value(&value, &placeholder)
    });
    display_text.bind_state(placeholder, {
        let value = value.clone();
        let placeholder = placeholder.clone();
        move |_| display_text_value(&value, &placeholder)
    });
    display_text
}

fn display_brush_value(
    using_placeholder: &DerivedCell<bool>,
    text_color: &State<Brush>,
    placeholder_color: &State<Brush>,
) -> Brush {
    if using_placeholder.get_val() {
        placeholder_color.get_ref().clone()
    } else {
        text_color.get_ref().clone()
    }
}

pub(super) fn derive_display_brush(
    using_placeholder: &DerivedCell<bool>,
    text_color: &State<Brush>,
    placeholder_color: &State<Brush>,
) -> Derived<Brush> {
    let display_color = Derived::new(display_brush_value(
        using_placeholder,
        text_color,
        placeholder_color,
    ));
    display_color.bind_cell(using_placeholder.as_state(), {
        let using_placeholder = using_placeholder.clone();
        let text_color = text_color.clone();
        let placeholder_color = placeholder_color.clone();
        move |_| display_brush_value(&using_placeholder, &text_color, &placeholder_color)
    });
    display_color.bind_state(text_color, {
        let using_placeholder = using_placeholder.clone();
        let text_color = text_color.clone();
        let placeholder_color = placeholder_color.clone();
        move |_| display_brush_value(&using_placeholder, &text_color, &placeholder_color)
    });
    display_color.bind_state(placeholder_color, {
        let using_placeholder = using_placeholder.clone();
        let text_color = text_color.clone();
        let placeholder_color = placeholder_color.clone();
        move |_| display_brush_value(&using_placeholder, &text_color, &placeholder_color)
    });
    display_color
}

pub(super) fn set_buffer_text(buffer: &mut Buffer, text: &str) {
    buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
}

pub(super) fn sync_display_buffer(buffer: &State<Buffer>, display_text: &Derived<String>) {
    let display_text = display_text.get().clone();
    buffer.update(|buffer| set_buffer_text(buffer, &display_text));
}

pub(super) fn buffer_to_string(buffer: &Buffer) -> String {
    let is_empty = buffer.lines.iter().all(|line| line.text().is_empty());
    if is_empty {
        String::new()
    } else {
        buffer
            .lines
            .iter()
            .map(|line| line.text())
            .collect::<Vec<_>>()
            .join("")
    }
}

pub(super) fn commit_text_value(
    value: &State<String>,
    validation_error: &State<Option<String>>,
    on_change: Option<&InputChangeHandler>,
    text: String,
) -> bool {
    if *value.get_ref() == text {
        return false;
    }
    value.set(text.clone());
    if let Some(on_change) = on_change {
        validation_error.set_if_changed(on_change(&text).err());
    }
    true
}

pub(super) fn apply_semantic_text_value(
    value: &State<String>,
    validation_error: &State<Option<String>>,
    on_change: Option<&InputChangeHandler>,
    requested: &AutomationValue,
) -> anyhow::Result<bool> {
    let AutomationValue::Text(text) = requested else {
        anyhow::bail!("text input requires a semantic text value");
    };
    Ok(commit_text_value(
        value,
        validation_error,
        on_change,
        text.clone(),
    ))
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use super::*;

    #[test]
    fn semantic_text_replacement_uses_the_normal_validation_path() {
        let value = State::new(String::from("old"));
        let validation_error = State::new(None);
        let calls = Rc::new(Cell::new(0));
        let calls_for_change = calls.clone();
        let on_change: InputChangeHandler = Rc::new(move |text| {
            calls_for_change.set(calls_for_change.get() + 1);
            (text != "blocked")
                .then_some(())
                .ok_or_else(|| String::from("blocked value"))
        });

        assert!(
            apply_semantic_text_value(
                &value,
                &validation_error,
                Some(&on_change),
                &AutomationValue::Text(String::from("blocked")),
            )
            .unwrap()
        );
        assert_eq!(&*value.get_ref(), "blocked");
        assert_eq!(validation_error.get_ref().as_deref(), Some("blocked value"));
        assert_eq!(calls.get(), 1);
        assert!(
            !apply_semantic_text_value(
                &value,
                &validation_error,
                Some(&on_change),
                &AutomationValue::Text(String::from("blocked")),
            )
            .unwrap()
        );
        assert_eq!(calls.get(), 1);

        assert!(
            apply_semantic_text_value(
                &value,
                &validation_error,
                Some(&on_change),
                &AutomationValue::Number(1.0),
            )
            .is_err()
        );
        assert_eq!(&*value.get_ref(), "blocked");
    }
}
