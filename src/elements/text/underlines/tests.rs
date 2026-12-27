use super::*;
use crate::{
    Brush, Color,
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};

#[macros::component(hierarchy: root { wrapper { text } })]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    wrapper: Rect,
    #[child]
    text: Text,
}

const BLUE: Color = Color::rgb(23, 97, 202);
const RED: Color = Color::rgb(209, 22, 53);

fn underline(color: Color, offset: f32) -> TextUnderlinePaint {
    TextUnderlinePaint {
        color,
        underline: TextUnderline::new(offset, 1.0).unwrap(),
    }
}

fn colors(text: &Text) -> Vec<Option<[u8; 4]>> {
    text.underline_fragments(&TextSpanPaints::default(), &InlineEllipsis::default())
        .unwrap()
        .into_iter()
        .map(|fragment| fragment.color)
        .collect()
}

fn settle(scene: &mut Scene, ctx: &mut BuildContext) {
    settled_semantic_snapshot(scene, ctx, (200.0, 100.0)).unwrap();
}

#[test]
fn scoped_underline_keeps_its_own_color_and_marks_only_paint() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        let source = StateCell::new(None);
        let line = underline(BLUE, 4.0);
        scene
            .text
            .text("Nested".to_owned())
            .color(Brush::Solid(RED))
            .underline(None);
        ctx.provide_text_underline(scene.id(), &source).unwrap();
        settle(scene.as_mut(), ctx);
        assert!(colors(&scene.text).is_empty());
        let id = scene.text.id();
        let before = *ctx.tree.layout(id).unwrap();
        scene
            .text
            .get_base_mut()
            .remove_dirty(Text::PAINT_DIRTY | Text::UNDERLINE_DIRTY);
        source.set(Some(line));
        assert!(scene.text.get_base().is_dirty(Text::UNDERLINE_DIRTY));
        assert!(
            !scene
                .text
                .get_base()
                .is_dirty(Text::TEXT_DIRTY | Text::PAINT_DIRTY)
        );
        assert!(!scene.text.get_base().is_common_dirty(Text::LAYOUT_DIRTY));
        assert!(!ctx.tree.is_dirty(id).unwrap());
        settle(scene.as_mut(), ctx);
        assert_eq!(*ctx.tree.layout(id).unwrap(), before);
        assert_eq!(colors(&scene.text), [Some([BLUE.r, BLUE.g, BLUE.b, 255])]);
        assert_eq!(*scene.text.props.attr.color.get(), Brush::Solid(RED));

        scene
            .text
            .color(Brush::Solid(BLUE))
            .underline(Some(line.underline));
        assert_eq!(
            colors(&scene.text),
            [None],
            "identical local and scoped strokes draw once"
        );
        scene
            .text
            .underline(Some(TextUnderline::new(2.0, 1.0).unwrap()));
        assert_eq!(
            colors(&scene.text),
            [Some([BLUE.r, BLUE.g, BLUE.b, 255]), None]
        );
        source.set(None);
        assert_eq!(colors(&scene.text), [None]);
    });
}

#[test]
fn flow_and_atomic_boundaries_stop_outer_paint_and_keep_local_origins() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        scene.text.text("In flow".to_owned());
        let root = scene.id();
        let wrapper = scene.wrapper.id();
        ctx.provide_text_underline(root, Some(underline(BLUE, 4.0)))
            .unwrap();
        ctx.provide_text_underline(wrapper, Some(underline(RED, 2.0)))
            .unwrap();
        let outer = Some([BLUE.r, BLUE.g, BLUE.b, 255]);
        let inner = Some([RED.r, RED.g, RED.b, 255]);
        settle(scene.as_mut(), ctx);
        assert_eq!(colors(&scene.text), [outer, inner]);
        ctx.redraw_signal.set(false);
        ctx.provide_text_underline(wrapper, Some(underline(RED, 2.0)))
            .unwrap();
        assert!(!ctx.redraw_signal.get());

        let structure = ctx.tree.structure_generation();
        scene
            .wrapper
            .position(absolute())
            .inset_left(px(8.0))
            .inset_top(px(10.0));
        settle(scene.as_mut(), ctx);
        assert_eq!(ctx.tree.structure_generation(), structure);
        assert_eq!(colors(&scene.text), [inner]);
        scene.wrapper.position(relative());
        settle(scene.as_mut(), ctx);
        assert_eq!(colors(&scene.text), [outer, inner]);

        ctx.set_text_decoration_boundary(wrapper, true).unwrap();
        settle(scene.as_mut(), ctx);
        assert_eq!(colors(&scene.text), [inner]);
        ctx.set_text_decoration_boundary(wrapper, false).unwrap();
        ctx.provide_text_underline(wrapper, None).unwrap();
        settle(scene.as_mut(), ctx);
        assert_eq!(colors(&scene.text), [outer]);

        // The leaf's committed flow policy also participates, even without a topology change.
        scene
            .text
            .position(absolute())
            .inset_left(px(0.0))
            .inset_top(px(0.0));
        settle(scene.as_mut(), ctx);
        assert!(colors(&scene.text).is_empty());
    });
}

#[test]
fn reparent_replacement_and_removal_retire_old_underline_subscriptions() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let peer = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        let original = StateCell::new(Some(underline(RED, 2.0)));
        let replacement = StateCell::new(Some(underline(BLUE, 4.0)));
        ctx.provide_text_underline(owner.id(), &original).unwrap();
        text.before_compute_layout(ctx, true).unwrap();
        ctx.provide_text_underline(owner.id(), &replacement)
            .unwrap();
        text.before_compute_layout(ctx, true).unwrap();

        ctx.redraw_signal.set(false);
        original.set(None);
        assert!(
            !ctx.redraw_signal.get(),
            "replaced source still wakes native Text"
        );
        ctx.tree.add_child(peer.id(), text.id()).unwrap();
        text.before_compute_layout(ctx, true).unwrap();
        assert!(text.underlines.paints().is_empty());
        ctx.redraw_signal.set(false);
        replacement.set(None);
        assert!(
            !ctx.redraw_signal.get(),
            "former owner still wakes the moved Text"
        );

        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        text.before_compute_layout(ctx, true).unwrap();
        replacement.set(Some(underline(BLUE, 2.0)));
        assert_eq!(text.underlines.paints().len(), 1);
        ctx.remove(text.id()).unwrap();
        ctx.redraw_signal.set(false);
        replacement.set(None);
        assert!(
            !ctx.redraw_signal.get(),
            "unmounted Text still subscribes to decoration"
        );
    });
}
