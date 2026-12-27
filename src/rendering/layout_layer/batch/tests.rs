use super::*;
use crate::rendering::backend::{PaintColor, Radius};

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, x + width, y + height)
}

fn canvas(bounds: Rect) -> Rc<Canvas> {
    let mut canvas = Canvas::new(240, 160, 1.5);
    canvas.push_rect(bounds, Radius::ZERO, PaintColor::WHITE);
    Rc::new(canvas)
}

fn chunk(
    ordinal: u32,
    canvas: &Rc<Canvas>,
    composition: FractionalPaintComposition,
) -> FractionalPaintChunk<'_> {
    FractionalPaintChunk {
        id: RetainedNodeId::new(10, ordinal),
        canvas,
        transform: Affine::IDENTITY,
        hit_bounds: None,
        composition,
    }
}

#[test]
fn placed_ink_and_hit_coverage_have_separate_uses() {
    let track = canvas(rect(5., 25., 12., 100.));
    let hit_only = Rc::new(Canvas::new(240, 160, 1.5));
    let overlay = canvas(rect(20., 40., 16., 16.));
    let mut track = chunk(
        0,
        &track,
        FractionalPaintComposition::Start(RetainedNodeId::new(11, 0)),
    );
    track.transform = Affine::translate((170., 0.));
    let direct = chunk(1, &overlay, FractionalPaintComposition::Direct);
    let mut hit_only = chunk(2, &hit_only, FractionalPaintComposition::Join);
    hit_only.hit_bounds = Some(rect(166., 35., 8., 10.));
    let chunks = [track, direct, hit_only];

    let plan = plan(&chunks, 10_000., 1.5);
    assert_eq!(plan.len(), 2);
    assert_eq!(plan[0].members.as_slice(), &[0, 2]);
    assert_eq!(plan[0].paint, Some(rect(175., 25., 12., 100.)));
    assert_eq!(plan[0].coverage, Some(rect(166., 25., 21., 100.)));
    assert_eq!(plan[1].members.as_slice(), &[1]);
}

#[test]
fn overlap_barriers_and_sparse_unions_preserve_order() {
    let seed = canvas(rect(25., 84., 60., 15.));
    let effect = canvas(rect(23., 110., 15., 13.));
    let button = canvas(rect(30., 115., 42., 22.));
    let seed = chunk(
        0,
        &seed,
        FractionalPaintComposition::Start(RetainedNodeId::new(11, 0)),
    );
    let mut effect = chunk(1, &effect, FractionalPaintComposition::Direct);
    let mut button = chunk(2, &button, FractionalPaintComposition::Join);
    assert_eq!(plan(&[seed, effect, button], 10_000., 1.5).len(), 3);

    effect.transform = Affine::translate((100., 0.));
    assert_eq!(
        plan(&[seed, effect, button], 10_000., 1.5)[0]
            .members
            .as_slice(),
        &[0, 2]
    );
    effect.composition = FractionalPaintComposition::Barrier;
    assert_eq!(plan(&[seed, effect, button], 10_000., 1.5).len(), 3);

    button.transform = Affine::translate((145., 0.));
    assert_eq!(plan(&[seed, button], 400., 1.5).len(), 2);
    let backdrop = chunk(3, button.canvas, FractionalPaintComposition::Barrier);
    assert_eq!(plan(&[seed, backdrop, button], 10_000., 1.5).len(), 3);
}

#[test]
fn related_tracks_can_pass_disjoint_isolated_paint_without_using_its_origin() {
    let track = canvas(rect(25., 84., 60., 15.));
    let thumb = canvas(rect(26., 111., 32., 8.));
    let duplicate = canvas(rect(56., 105., 100., 5.));
    let owner = RetainedNodeId::new(100, 0);
    let seed = chunk(
        0,
        &track,
        FractionalPaintComposition::Related {
            owner,
            layer: RetainedNodeId::new(10, 5),
        },
    );
    let isolated = chunk(
        1,
        &thumb,
        FractionalPaintComposition::Isolated {
            layer: RetainedNodeId::new(10, 6),
            origin: Point::new(26., 111.),
        },
    );
    let same = chunk(
        2,
        &duplicate,
        FractionalPaintComposition::Related {
            owner,
            layer: RetainedNodeId::new(10, 7),
        },
    );
    let different = chunk(
        3,
        &duplicate,
        FractionalPaintComposition::Related {
            owner: RetainedNodeId::new(101, 0),
            layer: RetainedNodeId::new(10, 8),
        },
    );
    let planned = plan(&[seed, isolated, same, different], 10_000., 1.5);
    assert_eq!(planned.len(), 3);
    assert_eq!(planned[0].members.as_slice(), &[0, 2]);
    assert_eq!(planned[1].members.as_slice(), &[1]);
    assert_eq!(planned[1].origin, Some(Point::new(26., 111.)));
    assert_eq!(planned[2].members.as_slice(), &[3]);
}

#[test]
fn scaled_area_budget_can_include_nearby_paint_at_higher_backing_scale() {
    use crate::core::layout_paint::max_uncovered_area;
    let home = canvas(rect(3., 6., 200., 30.));
    let guest = canvas(rect(2., 119., 56., 16.));
    let seed = chunk(
        0,
        &home,
        FractionalPaintComposition::Start(RetainedNodeId::new(4, 0)),
    );
    let sibling = chunk(1, &guest, FractionalPaintComposition::Join);
    let chunks = [seed, sibling];
    assert_eq!(plan(&chunks, max_uncovered_area(1.25), 1.25).len(), 2);
    let shared = plan(&chunks, max_uncovered_area(1.5), 1.5);
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].coverage, Some(rect(2., 6., 201., 129.)));
}
