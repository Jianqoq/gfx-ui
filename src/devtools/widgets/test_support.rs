//! Shared semantic checks for component-owned reactive computations.
use gfx_ui::{
    build::{BuildContext, Widget},
    elements::Rect,
    testing::semantic_snapshot,
    var::{CheckedDerived, CheckedDerivedCell, StateCell},
};

pub(super) trait CheckedOutput {
    fn fail_when_false(&self, source: &StateCell<bool>);
    fn failed(&self) -> bool;
}

impl<T: Copy + 'static> CheckedOutput for CheckedDerivedCell<T> {
    fn fail_when_false(&self, source: &StateCell<bool>) {
        let valid = source.clone();
        let initial = self.get_val();
        self.bind([source.dependency()], move || {
            anyhow::ensure!(valid.get_val(), "owned computation failed");
            Ok(initial)
        });
    }

    fn failed(&self) -> bool {
        self.check().is_err()
    }
}

impl<T: Clone + 'static> CheckedOutput for CheckedDerived<T> {
    fn fail_when_false(&self, source: &StateCell<bool>) {
        let valid = source.clone();
        let initial = (*self.get()).clone();
        self.bind([source.dependency()], move || {
            anyhow::ensure!(valid.get_val(), "owned computation failed");
            Ok(initial.clone())
        });
    }

    fn failed(&self) -> bool {
        self.check().is_err()
    }
}

#[track_caller]
pub(super) fn assert_owner_retires(
    outputs: &[&dyn CheckedOutput],
    widget: &mut impl Widget,
    ctx: &mut BuildContext<'_>,
) {
    let source = StateCell::new(true);
    for output in outputs {
        output.fail_when_false(&source);
    }
    let check = |failed, stage| {
        for (index, output) in outputs.iter().enumerate() {
            assert_eq!(output.failed(), failed, "output {index} after {stage}");
        }
    };
    source.set(false);
    check(true, "source failure");
    widget.drop_events(ctx).unwrap();
    check(true, "event teardown");
    widget.drop_widget(ctx).unwrap();
    check(false, "widget removal");
    source.set(true);
    source.set(false);
    check(false, "changing a detached source");
    let mut remaining = Rect::build(ctx).unwrap();
    semantic_snapshot(remaining.as_mut(), ctx, (20.0, 20.0)).unwrap();
    remaining.drop_widget(ctx).unwrap();
}
