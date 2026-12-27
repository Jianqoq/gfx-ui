//! Shared semantic checks for component-owned reactive computations.
use gfx_ui::{
    build::{BuildContext, Widget},
    elements::Rect,
    testing::semantic_snapshot,
    var::{CheckedDerived, CheckedDerivedCell, StateCell},
};

pub(crate) fn assert_cell_owner_retires<W: Widget, T: Copy + 'static>(
    widget: &mut W,
    ctx: &mut BuildContext<'_>,
    output: CheckedDerivedCell<T>,
) {
    let source = StateCell::new(true);
    let valid = source.clone();
    let initial = output.get_val();
    output.bind([source.dependency()], move || {
        anyhow::ensure!(valid.get_val(), "owned computation failed");
        Ok(initial)
    });
    assert_owner_retires(widget, ctx, source, || output.check());
}

pub(crate) fn assert_owner_retires_state<W: Widget, T: Clone + 'static>(
    widget: &mut W,
    ctx: &mut BuildContext<'_>,
    output: CheckedDerived<T>,
) {
    let source = StateCell::new(true);
    let valid = source.clone();
    let initial = (*output.get()).clone();
    output.bind([source.dependency()], move || {
        anyhow::ensure!(valid.get_val(), "owned computation failed");
        Ok(initial.clone())
    });
    assert_owner_retires(widget, ctx, source, || output.check());
}

#[track_caller]
fn assert_owner_retires<W: Widget>(
    widget: &mut W,
    ctx: &mut BuildContext<'_>,
    source: StateCell<bool>,
    check: impl Fn() -> gfx_ui::errors::Result<()>,
) {
    source.set(false);
    assert!(check().is_err());
    widget.drop_events(ctx).unwrap();
    assert!(
        check().is_err(),
        "event teardown must preserve the live computation"
    );
    widget.drop_widget(ctx).unwrap();
    assert!(check().is_ok());
    source.set(true);
    source.set(false);
    assert!(
        check().is_ok(),
        "removed owners must detach their source computation"
    );
    let mut remaining = Rect::build(ctx).unwrap();
    semantic_snapshot(remaining.as_mut(), ctx, (20.0, 20.0)).unwrap();
    remaining.drop_widget(ctx).unwrap();
}
