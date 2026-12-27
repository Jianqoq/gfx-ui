//! Grid auto tracks need a word-wrapped Text's minimum, not its unwrapped maximum width.
use gfx_ui::{
    build::Widget,
    elements::{Rect, Text},
    layout::StyleExt,
    lib::taffy::{
        GridTemplateComponent, MaxTrackSizingFunction, MinTrackSizingFunction, TrackSizingFunction,
    },
    macros::component,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    text::TextWrap,
};
#[component(hierarchy:root {icon body {text}})]
struct Wrapped {
    #[child]
    root: Rect,
    #[child]
    icon: Rect,
    #[child]
    body: Rect,
    #[child]
    text: Text,
}
impl Wrapped {
    fn configure(&mut self) {
        self.root
            .display(grid())
            .width(px(180.0))
            .grid_template_columns(vec![
                GridTemplateComponent::Single(TrackSizingFunction {
                    min: MinTrackSizingFunction::auto(),
                    max: MaxTrackSizingFunction::auto(),
                }),
                GridTemplateComponent::Single(TrackSizingFunction {
                    min: MinTrackSizingFunction::auto(),
                    max: MaxTrackSizingFunction::fr(1.0),
                }),
            ])
            .gap_width(px(8.0));
        self.icon.width(px(16.0)).height(px(16.0));
        self.body.flex_direction(flex_column());
        self.text.text("The selected history range includes dates without data. Review the configuration before starting a new replay.".to_owned()).width(pct(100.0)).font_size(14.0).line_height(20.0).wrap(TextWrap::Word);
    }
}
#[test]
fn word_min_content_does_not_force_an_auto_grid_track_to_its_maximum_width() {
    with_build_context(|ctx| {
        let mut w = Wrapped::build(ctx).unwrap();
        w.configure();
        semantic_snapshot(w.as_mut(), ctx, (180.0, 400.0)).unwrap();
        assert_eq!(w.body.get_base().world_bounds().width(), 156.0);
        assert_eq!(w.text.get_base().world_bounds().width(), 156.0);
        assert!(w.text.get_base().world_bounds().height() > 20.0);
        assert!(
            w.text
                .get_buffer()
                .layout_runs()
                .all(|line| line.line_w <= 156.0)
        );
    });
}
#[test]
fn nowrap_preserves_max_content_overflow_instead_of_forcing_word_wrapping() {
    with_build_context(|ctx| {
        let mut w = Wrapped::build(ctx).unwrap();
        w.configure();
        w.text.wrap(TextWrap::None);
        semantic_snapshot(w.as_mut(), ctx, (180.0, 400.0)).unwrap();
        assert!(w.body.get_base().world_bounds().width() > 156.0);
        assert_eq!(w.text.get_base().world_bounds().height(), 20.0);
    });
}
