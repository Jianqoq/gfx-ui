use super::*;
use crate::{
    input::MouseButton,
    interaction::{PointerButtonChange, PointerButtonEvent, WindowPointer},
};

fn button(
    ctx: &BuildContext<'_>,
    id: ElementId,
    position: (f32, f32),
    modifiers: ModifiersState,
    down: bool,
) {
    let primary = MouseButton::Left;
    let held = [primary];
    ctx.scene
        .pointer_button_observers
        .notify(
            PointerButtonEvent {
                pointer: WindowPointer::new(
                    position,
                    Some(id),
                    ctx.tree,
                    if down { &held } else { &[] },
                    modifiers,
                ),
                change: if down {
                    PointerButtonChange::Pressed {
                        button: primary,
                        first: true,
                    }
                } else {
                    PointerButtonChange::Released {
                        button: primary,
                        last: true,
                    }
                },
            },
            |_| true,
        )
        .unwrap();
}

fn move_held(ctx: &BuildContext<'_>, id: ElementId, position: (f32, f32)) {
    ctx.scene
        .pointer_observers
        .notify(
            WindowPointer::new(
                position,
                Some(id),
                ctx.tree,
                &[MouseButton::Left],
                ModifiersState::empty(),
            ),
            |_| true,
        )
        .unwrap();
}

#[test]
fn a_repeat_press_inside_an_atomic_selection_resolves_at_release() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        let text = scene.a.id();
        ctx.provide_text_selection_style(
            text,
            TextSelectionStyle {
                user_select: Some(TextUserSelect::All),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        let group = document.selection();
        let (left, y) = glyph(&scene.a, false);
        let right = glyph(&scene.a, true).0;
        let start = (left + (right - left) * 0.30, y);
        let inside = (left + (right - left) * 0.68, y);
        let plain = ModifiersState::empty();
        let select = |ctx: &BuildContext<'_>| {
            button(ctx, text, start, plain, true);
            button(ctx, text, start, plain, false);
            assert_eq!(group.selected_text().as_deref(), Some("Alpha"));
        };

        select(ctx);
        button(ctx, text, inside, plain, true);
        assert_eq!(group.selected_text().as_deref(), Some("Alpha"));
        button(ctx, text, inside, plain, false);
        assert!(group.range().is_none());

        select(ctx);
        button(ctx, text, inside, plain, true);
        let moved = (inside.0 + 1., inside.1);
        move_held(ctx, text, moved);
        button(ctx, text, moved, plain, false);
        assert_eq!(group.selected_text().as_deref(), Some("Alpha"));

        group.clear();
        group.pointer_cancelled();
        button(ctx, text, inside, plain, true);
        move_held(ctx, text, start);
        button(ctx, text, start, plain, false);
        assert_eq!(group.selected_text().as_deref(), Some("Alpha"));
        // Movement within All can leave its extent unchanged. It still ends the
        // click-count sequence, so a fresh press at the old drag origin can clear.
        button(ctx, text, inside, plain, true);
        button(ctx, text, inside, plain, false);
        assert!(group.range().is_none());

        select(ctx);
        button(ctx, text, inside, ModifiersState::SHIFT, true);
        button(ctx, text, inside, ModifiersState::SHIFT, false);
        let adjusted = group.selected_text().unwrap();
        assert!(adjusted.starts_with('A') && adjusted.len() < "Alpha".len());

        group.set_range(Some(range(text, 0, text, 5))).unwrap();
        group.pointer_cancelled();
        button(ctx, text, inside, plain, true);
        let replacement = range(scene.c.id(), 0, scene.c.id(), 5);
        group.set_range(Some(replacement)).unwrap();
        button(ctx, text, inside, plain, false);
        assert_eq!(group.range(), Some(replacement));
    });
}

#[test]
fn container_padding_uses_the_prepared_text_and_the_actual_hosts_policy() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        scene.root.pad(px(10.));
        scene.wrap.pad(px(10.));
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();

        let group = document.selection();
        let text = scene.b.id();
        let host = scene.wrap.id();
        let plain = ModifiersState::empty();
        let (left, y) = glyph(&scene.b, false);
        let right = glyph(&scene.b, true).0;
        let middle = (left.midpoint(right), y);
        let mid = group.point_at(text, middle.0, middle.1).unwrap().unwrap();
        let offsets = || {
            let selected = group.range().unwrap();
            assert_eq!(
                (selected.anchor.member, selected.active.member),
                (text, text)
            );
            assert_eq!(
                (selected.anchor.cursor.line, selected.active.cursor.line),
                (0, 0)
            );
            (selected.anchor.cursor.index, selected.active.cursor.index)
        };

        for (padding, endpoint) in [(left - 5., 0), (right + 5., 4)] {
            group.pointer_cancelled();
            group.clear();
            button(ctx, host, (padding, y), plain, true);
            assert_eq!(offsets(), (endpoint, endpoint));
            ctx.scene
                .pointer_observers
                .notify(
                    WindowPointer::new(middle, Some(text), ctx.tree, &[MouseButton::Left], plain),
                    |_| true,
                )
                .unwrap();
            assert_eq!(offsets(), (endpoint, mid.cursor.index));
            button(ctx, text, middle, plain, false);
        }

        // The document background is also a real native container with several text
        // descendants. A hit alongside Beta uses that row's caret, not the first member.
        group.clear();
        button(ctx, scene.root.id(), (4., y), plain, true);
        assert_eq!(offsets(), (0, 0));
        button(ctx, scene.root.id(), (4., y), plain, false);

        let set_policy = |ctx: &mut BuildContext<'_>, owner, user_select| {
            ctx.provide_text_selection_style(
                owner,
                TextSelectionStyle {
                    user_select: Some(user_select),
                    ..Default::default()
                },
            )
            .unwrap();
        };
        group.clear();
        group.pointer_cancelled();
        set_policy(ctx, host, TextUserSelect::All);
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        button(ctx, host, (left - 5., y), plain, true);
        button(ctx, host, (left - 5., y), plain, false);
        assert_eq!(group.selected_text().as_deref(), Some("Beta"));
        button(ctx, host, (right + 5., y), plain, true);
        assert_eq!(group.selected_text().as_deref(), Some("Beta"));
        button(ctx, host, (right + 5., y), plain, false);
        assert!(group.range().is_none());

        // The hit surface's policy is independent of admission of an explicit Text
        // child. Changing None to Text must refresh the surface even with the same members.
        set_policy(ctx, text, TextUserSelect::Text);
        set_policy(ctx, host, TextUserSelect::None);
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(group.contains_member(text));
        button(ctx, host, (left - 5., y), plain, true);
        button(ctx, host, (left - 5., y), plain, false);
        assert!(group.range().is_none());
        set_policy(ctx, host, TextUserSelect::Text);
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        button(ctx, host, (left - 5., y), plain, true);
        button(ctx, host, (left - 5., y), plain, false);
        assert_eq!(offsets(), (0, 0));
    });
}
