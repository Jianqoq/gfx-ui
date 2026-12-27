//! Native border style binding remains separate from geometry and hit/semantic ownership.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::*,
    props::{BorderRadius, BorderStyle, BorderWidths},
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
#[test]
fn changing_border_style_preserves_committed_bounds_and_identity() {
    with_build_context(|ctx| {
        let mut r = Rect::build(ctx).unwrap();
        r.width(px(264.))
            .height(px(58.))
            .border_radius(BorderRadius::all(14.))
            .border_widths(BorderWidths::all(1.));
        let style = StateCell::new(BorderStyle::Solid);
        r.border_style(&style);
        let before = settled_semantic_snapshot(r.as_mut(), ctx, (300., 80.)).unwrap();
        for value in [BorderStyle::Dashed, BorderStyle::Solid, BorderStyle::Dashed] {
            style.set(value);
            assert_eq!(r.get_border_style(), value);
            let after = settled_semantic_snapshot(r.as_mut(), ctx, (300., 80.)).unwrap();
            assert_eq!(before.nodes, after.nodes);
        }
    });
}
