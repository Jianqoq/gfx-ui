//! Commit pointer selection only after the live viewport query succeeds.
use gfx_ui::{elements::TextSelectionHandle, var::State};

pub(super) fn start_selection_drag(
    selection: &TextSelectionHandle,
    preedit: &State<Option<String>>,
    start: (f32, f32),
    position: (f32, f32),
    prepare_scroll: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    // Geometry is fallible; commit neither composition cancellation nor cursor changes first.
    prepare_scroll()?;
    preedit.set(None);
    selection.pointer_drag_started(start.0, start.1, position.0, position.1);
    Ok(())
}

pub(super) fn extend_selection_drag(
    selection: &TextSelectionHandle,
    position: (f32, f32),
    prepare_scroll: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    prepare_scroll()?;
    selection.extend_to(position.0, position.1);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::widgets::input::Input;
    use gfx_ui::{
        build::{ElementSetup, Widget},
        testing::{semantic_snapshot, with_build_context},
    };

    #[test]
    fn failed_drag_geometry_preserves_composition_and_the_existing_text_range() {
        with_build_context(|ctx| {
            let mut input = Input::build(ctx).unwrap();
            input.setup_styles(()).unwrap();
            input.value.set("selected text".to_owned());
            input.preedit.set(Some("composition".to_owned()));
            semantic_snapshot(input.as_mut(), ctx, (240.0, 40.0)).unwrap();
            input.selection.select_all();
            let before = input.selection.get();
            assert!(before.has_range());
            assert!(
                start_selection_drag(
                    &input.selection,
                    &input.preedit,
                    (0.0, 0.0),
                    (0.0, 0.0),
                    || anyhow::bail!("viewport unavailable")
                )
                .is_err()
            );
            assert_eq!(input.preedit.get_ref().as_deref(), Some("composition"));
            assert_eq!(input.selection.get(), before);
            assert!(
                extend_selection_drag(&input.selection, (0.0, 0.0), || anyhow::bail!(
                    "viewport unavailable"
                ))
                .is_err()
            );
            assert_eq!(input.selection.get(), before);
        });
    }
}
