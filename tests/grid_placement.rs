//! External components need genuine grid placement, including reactive track spans.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    lib::taffy::{GridPlacement, Line},
    macros::component,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    var::State,
};

#[component(hierarchy: root { spanning first second })]
struct GridScene {
    #[child]
    root: Rect,
    #[child]
    spanning: Rect,
    #[child]
    first: Rect,
    #[child]
    second: Rect,
}
fn tracks(start: i16, span: u16) -> Line<GridPlacement<String>> {
    Line {
        start: GridPlacement::Line(start.into()),
        end: GridPlacement::Span(span),
    }
}
impl GridScene {
    fn configure(&mut self) {
        self.root
            .display(grid())
            .width(px(120.0))
            .height(px(44.0))
            .grid_template_columns(vec![col(1.0), col(1.0)])
            .grid_template_rows(vec![col(1.0), col(1.0)])
            .gap_width(px(8.0))
            .gap_height(px(4.0));
    }
}
#[test]
fn reactive_grid_placement_spans_real_tracks_without_replacing_nodes() {
    with_build_context(|ctx| {
        let mut scene = GridScene::build(ctx).unwrap();
        scene.configure();
        let row = State::new(tracks(1, 2));
        let column = State::new(tracks(2, 1));
        scene.spanning.grid_row(&row).grid_column(&column);
        let id = scene.spanning.id();
        semantic_snapshot(&mut *scene, ctx, (120.0, 44.0)).unwrap();
        let bounds = scene.spanning.get_base().world_bounds();
        assert_eq!(
            (bounds.x0, bounds.y0, bounds.width(), bounds.height()),
            (64.0, 0.0, 56.0, 44.0)
        );
        assert_eq!(scene.first.get_base().world_bounds().x0, 0.0);
        assert_eq!(scene.second.get_base().world_bounds().y0, 24.0);
        row.set(tracks(2, 1));
        column.set(tracks(1, 1));
        semantic_snapshot(&mut *scene, ctx, (120.0, 44.0)).unwrap();
        let bounds = scene.spanning.get_base().world_bounds();
        assert_eq!(
            (bounds.x0, bounds.y0, bounds.width(), bounds.height()),
            (0.0, 24.0, 56.0, 20.0)
        );
        assert_eq!(scene.spanning.id(), id);
    });
}
#[test]
fn replacing_grid_sources_retires_old_placements_and_preserves_negative_line_semantics() {
    with_build_context(|ctx| {
        let mut scene = GridScene::build(ctx).unwrap();
        scene.configure();
        let row = State::new(tracks(1, 1));
        let column = State::new(tracks(1, 1));
        scene.spanning.grid_row(&row).grid_column(&column);
        semantic_snapshot(&mut *scene, ctx, (120.0, 44.0)).unwrap();
        let replacement = State::new(tracks(-2, 1));
        scene
            .spanning
            .grid_column(&replacement)
            .grid_row(tracks(2, 1));
        row.set(tracks(1, 2));
        column.set(tracks(1, 2));
        semantic_snapshot(&mut *scene, ctx, (120.0, 44.0)).unwrap();
        let bounds = scene.spanning.get_base().world_bounds();
        assert_eq!(
            (bounds.x0, bounds.y0, bounds.width(), bounds.height()),
            (64.0, 24.0, 56.0, 20.0)
        );
        replacement.set(tracks(1, 1));
        semantic_snapshot(&mut *scene, ctx, (120.0, 44.0)).unwrap();
        assert_eq!(scene.spanning.get_base().world_bounds().x0, 0.0);
    });
}
