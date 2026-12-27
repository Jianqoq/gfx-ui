use super::*;
use crate::{
    build::Widget,
    elements::{Rect, Text, TextGroupSelection, TextSelectionPoint},
    input::ModifiersState,
    interaction::flags::Interaction,
    layout::StyleExt,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
use cosmic_text::Cursor;

mod atomic_pointer;
mod local_fallback;
mod portals;

#[crate::macros::component(hierarchy:root {a wrap {b} c editor standalone})]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    a: Text,
    #[child]
    wrap: Rect,
    #[child]
    b: Text,
    #[child]
    c: Text,
    #[child]
    editor: Text,
    #[child]
    standalone: Text,
}
fn setup(ctx: &mut BuildContext) -> (Box<Scene>, TextSelectionDocument) {
    let mut scene = Scene::build(ctx).unwrap();
    scene
        .root
        .width(px(360.))
        .height(px(200.))
        .flex_direction(flex_column());
    scene.a.text("Alpha".to_owned());
    scene.b.text("Beta".to_owned());
    scene.c.text("Gamma".to_owned());
    scene.editor.text("Private editor".to_owned());
    scene.editor.editing_handle();
    scene
        .standalone
        .text("Local selection".to_owned())
        .selectable(ctx)
        .unwrap();
    let document = TextSelectionDocument::new(ctx, scene.root.as_ref()).unwrap();
    settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
    (scene, document)
}
fn range(a: ElementId, start: usize, b: ElementId, end: usize) -> TextGroupSelection {
    TextGroupSelection {
        anchor: TextSelectionPoint {
            member: a,
            cursor: Cursor::new(0, start),
        },
        active: TextSelectionPoint {
            member: b,
            cursor: Cursor::new(0, end),
        },
    }
}
fn glyph(text: &Text, end: bool) -> (f32, f32) {
    let length = text.get_buffer().lines[0].text().len();
    let boxes = text
        .range_rects(crate::elements::TextSelection::new(
            Some(Cursor::new(0, 0)),
            Some(Cursor::new(0, length)),
        ))
        .unwrap();
    let rect = boxes[0];
    (
        rect.0 + if end { rect.2 - 0.05 } else { 0.05 },
        rect.1 + rect.3 / 2.,
    )
}

#[test]
fn authored_all_expands_pointer_endpoints_to_the_source_subtree() {
    use crate::{
        input::MouseButton,
        interaction::{PointerButtonChange, PointerButtonEvent, WindowPointer},
    };
    use std::cell::Cell;

    let primary = MouseButton::Left;
    let press = |ctx: &BuildContext<'_>, text: &Text, modifiers| {
        let (x, y) = glyph(text, false);
        let end = glyph(text, true).0;
        let suppressed = Cell::new(false);
        let held = [primary];
        let pointer = WindowPointer::new(
            ((x + end) / 2., y),
            Some(text.id()),
            ctx.tree,
            &held,
            modifiers,
        )
        .with_click_suppression(&suppressed);
        ctx.scene
            .pointer_button_observers
            .notify(
                PointerButtonEvent {
                    pointer,
                    change: PointerButtonChange::Pressed {
                        button: primary,
                        first: true,
                    },
                },
                |_| true,
            )
            .unwrap();
        suppressed.get()
    };

    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        let group = document.selection();
        let declare = |ctx: &mut BuildContext<'_>, owner, user_select| {
            ctx.provide_text_selection_style(
                owner,
                TextSelectionStyle {
                    user_select: Some(user_select),
                    ..Default::default()
                },
            )
            .unwrap();
        };
        declare(ctx, scene.root.id(), TextUserSelect::All);
        declare(ctx, scene.a.id(), TextUserSelect::All);
        declare(ctx, scene.wrap.id(), TextUserSelect::Text);
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();

        // A nested All uses its enclosing All extent. Explicit Text still contributes
        // within that extent, but starts ordinary character selection when hit directly.
        assert!(!press(ctx, &scene.a, ModifiersState::default()));
        assert_eq!(group.selected_text().as_deref(), Some("Alpha\nBeta\nGamma"));
        group.pointer_cancelled();
        assert!(!press(ctx, &scene.b, ModifiersState::default()));
        assert!(group.selected_text().is_none());
        group.pointer_cancelled();

        declare(ctx, scene.wrap.id(), TextUserSelect::None);
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(!press(ctx, &scene.c, ModifiersState::default()));
        assert_eq!(group.selected_text().as_deref(), Some("Alpha\nGamma"));
        group.pointer_cancelled();

        declare(ctx, scene.root.id(), TextUserSelect::Text);
        declare(ctx, scene.wrap.id(), TextUserSelect::All);
        ctx.provide_text_selection_host(scene.wrap.id(), Some(TextSelectionHost::Button))
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        group.clear();
        // An authored Button keeps its click and selects the entire child span.
        assert!(!press(ctx, &scene.b, ModifiersState::default()));
        assert_eq!(group.selected_text().as_deref(), Some("Beta"));
        group.pointer_cancelled();

        ctx.provide_text_selection_host(scene.wrap.id(), Some(TextSelectionHost::Link))
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        group.clear();
        assert!(!press(ctx, &scene.b, ModifiersState::default()));
        assert_eq!(group.selected_text().as_deref(), Some("Beta"));
        group.pointer_cancelled();
        assert!(!press(ctx, &scene.b, ModifiersState::ALT));
        assert!(group.selected_text().is_none());
        group.pointer_cancelled();

        assert!(!press(ctx, &scene.c, ModifiersState::default()));
        let held = [primary];
        let suppressed = Cell::new(false);
        let (left, y) = glyph(&scene.b, false);
        let right = glyph(&scene.b, true).0;
        let pointer = WindowPointer::new(
            (left + (right - left) * 0.55, y),
            Some(scene.b.id()),
            ctx.tree,
            &held,
            ModifiersState::default(),
        )
        .with_click_suppression(&suppressed);
        ctx.scene
            .pointer_observers
            .notify(pointer, |_| true)
            .unwrap();
        assert_eq!(
            group.range().unwrap().active,
            TextSelectionPoint {
                member: scene.b.id(),
                cursor: Cursor::new(0, 0),
            }
        );
        assert!(group.selected_text().unwrap().starts_with("Beta\n"));
        assert!(suppressed.get());
    });
}

#[test]
fn prepared_text_joins_in_native_order_without_focus_or_shadow_editors() {
    with_build_context(|ctx| {
        let (scene, document) = setup(ctx);
        let selection = document.selection();
        for text in [&scene.a, &scene.b, &scene.c] {
            assert!(selection.contains_member(text.id()));
            let flags = text.get_base().get_interaction().get();
            assert!(!flags.contains(Interaction::FOCUSABLE));
            assert!(!flags.contains(Interaction::DRAGGABLE));
        }
        assert!(!selection.contains_member(scene.editor.id()));
        assert!(!selection.contains_member(scene.standalone.id()));
        selection.select_all().unwrap();
        assert_eq!(
            selection.selected_text().as_deref(),
            Some("Alpha\nBeta\nGamma")
        );
    });
}
#[test]
fn ordinary_text_outside_an_opted_in_document_keeps_no_selection_allocations() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("Outside".to_owned());
        settled_semantic_snapshot(text.as_mut(), ctx, (80., 24.)).unwrap();
        assert!(text.selection.is_none());
    });
}
#[test]
fn inherited_none_is_overridden_by_explicit_text_and_native_hosts_are_not_aria_roles() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        ctx.provide_text_selection_style(
            scene.wrap.id(),
            TextSelectionStyle {
                user_select: Some(TextUserSelect::None),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(!document.selection().contains_member(scene.b.id()));
        ctx.provide_text_selection_style(
            scene.b.id(),
            TextSelectionStyle {
                user_select: Some(TextUserSelect::Text),
                ..Default::default()
            },
        )
        .unwrap();
        scene
            .c
            .semantic_role(crate::semantics::SemanticRole::Button);
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(document.selection().contains_member(scene.b.id()));
        assert!(
            document.0.members.borrow()[&scene.c.id()]
                .policy
                .permits_pointer(ModifiersState::empty())
        );
        ctx.provide_text_selection_host(scene.c.id(), Some(TextSelectionHost::Button))
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(
            !document.0.members.borrow()[&scene.c.id()]
                .policy
                .permits_pointer(ModifiersState::empty())
        );
        ctx.provide_text_selection_host(scene.c.id(), Some(TextSelectionHost::Button))
            .unwrap();
        ctx.provide_text_selection_style(
            scene.c.id(),
            TextSelectionStyle {
                user_select: Some(TextUserSelect::Text),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(
            document.0.members.borrow()[&scene.c.id()]
                .policy
                .permits_pointer(ModifiersState::empty())
        );
        ctx.provide_text_selection_host(scene.c.id(), Some(TextSelectionHost::Link))
            .unwrap();
        ctx.provide_text_selection_style(
            scene.c.id(),
            TextSelectionStyle {
                user_select: Some(TextUserSelect::Text),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        let policy = &document.0.members.borrow()[&scene.c.id()].policy;
        assert!(!policy.permits_pointer(ModifiersState::empty()));
        assert!(policy.permits_pointer(ModifiersState::ALT));
    });
}
#[test]
fn stable_preparation_does_not_reconcile_or_cancel_a_live_native_drag() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        let selection = document.selection();
        let (x, y) = glyph(&scene.a, false);
        assert!(
            selection
                .pointer_pressed(scene.a.id(), x, y, ModifiersState::empty())
                .unwrap()
        );
        let (x, y) = glyph(&scene.b, true);
        assert!(selection.pointer_moved(scene.b.id(), x, y).unwrap());
        // An unrelated live label changes while the selection gesture is still held.
        scene.c.text("Gamma updated".to_owned());
        for _ in 0..3 {
            settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        }
        let (x, y) = glyph(&scene.c, true);
        assert!(selection.pointer_moved(scene.c.id(), x, y).unwrap());
        assert_eq!(
            selection.selected_text().as_deref(),
            Some("Alpha\nBeta\nGamma updated")
        );
        selection.pointer_released();
    });
}
#[test]
fn unrelated_source_edits_do_not_republish_selected_text_or_walk_membership() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        let selection = document.selection();
        selection
            .set_range(Some(range(scene.a.id(), 0, scene.a.id(), 3)))
            .unwrap();
        let before = document.0.prepared.get();
        let count = Rc::new(Cell::new(0));
        let output = count.clone();
        let _watch = scene
            .a
            .selection_handle()
            .watch(move |_| output.set(output.get() + 1));
        scene.c.text("Updated source".to_owned());
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert_eq!(document.0.prepared.get(), before);
        assert_eq!(count.get(), 0);
        assert_eq!(selection.selected_text().as_deref(), Some("Alp"));
    });
}
#[test]
fn hidden_members_retire_and_return_in_authored_order_while_endpoints_survive() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        let selection = document.selection();
        selection.select_all().unwrap();
        scene.wrap.visible(false);
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(!selection.contains_member(scene.b.id()));
        assert_eq!(selection.selected_text().as_deref(), Some("Alpha\nGamma"));
        scene.wrap.visible(true);
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(selection.contains_member(scene.b.id()));
        assert_eq!(
            selection.selected_text().as_deref(),
            Some("Alpha\nBeta\nGamma")
        );
    });
}
#[test]
fn unmount_retires_members_and_document_even_when_application_handles_survive() {
    with_build_context(|ctx| {
        let (scene, document) = setup(ctx);
        let selection = document.selection();
        selection.select_all().unwrap();
        let commands = selection.commands();
        ctx.remove(scene.b.id()).unwrap();
        assert!(!selection.contains_member(scene.b.id()));
        assert_eq!(selection.selected_text().as_deref(), Some("Alpha\nGamma"));
        ctx.remove(scene.root.id()).unwrap();
        assert!(!document.is_alive());
        assert!(!commands.copy.is_enabled());
        assert!(!commands.select_all.is_enabled());
        assert!(document.0.members.borrow().is_empty());
    });
}
#[test]
fn failed_standalone_opt_in_preserves_document_ownership_and_command_registration() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        let group = document.selection();
        group.select_all().unwrap();
        let before = group.range();
        ctx.register_command(
            scene.a.id(),
            &crate::Command::new("edit.select_all", "Existing action", |_| Ok(())),
        )
        .unwrap();
        assert!(scene.a.selectable(ctx).is_err());
        assert!(
            group.contains_member(scene.a.id()),
            "A failed opt-in retired document membership"
        );
        assert_eq!(group.range(), before);
        assert!(
            ctx.register_command(
                scene.a.id(),
                &crate::Command::new("edit.copy", "Application copy", |_| Ok(()))
            )
            .is_ok(),
            "A failed standalone setup left its Copy command installed"
        );
    });
}

#[test]
fn local_event_teardown_cannot_hide_a_document_owned_selection() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        document.selection().select_all().unwrap();
        assert!(scene.a.selection_handle().visible.get_val());
        scene.a.drop_events(ctx).unwrap();
        assert!(
            scene.a.selection_handle().visible.get_val(),
            "Local event teardown hid selection owned by the root document"
        );
        assert_eq!(
            document.selection().selected_text().as_deref(),
            Some("Alpha\nBeta\nGamma")
        );
    });
}

#[test]
fn authored_selection_style_replacement_must_preserve_the_native_button_host() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        ctx.provide_text_selection_host(scene.c.id(), Some(TextSelectionHost::Button))
            .unwrap();
        ctx.provide_text_selection_style(
            scene.c.id(),
            TextSelectionStyle {
                user_select: Some(TextUserSelect::Text),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(
            document.0.members.borrow()[&scene.c.id()]
                .policy
                .permits_pointer(ModifiersState::empty())
        );
        ctx.provide_text_selection_style(scene.c.id(), TextSelectionStyle::default())
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(
            !document.0.members.borrow()[&scene.c.id()]
                .policy
                .permits_pointer(ModifiersState::empty()),
            "Clearing an authored style erased the actual native button kind"
        );
    });
}

#[test]
fn document_registration_is_idempotent_and_rejects_a_different_live_root() {
    with_build_context(|ctx| {
        let (scene, document) = setup(ctx);
        let again = TextSelectionDocument::new(ctx, scene.root.as_ref()).unwrap();
        assert!(Rc::ptr_eq(&again.0, &document.0));
        assert!(TextSelectionDocument::new(ctx, scene.wrap.as_ref()).is_err());
        assert!(document.is_alive());
    });
}
#[test]
fn membership_tracks_authored_reordering_instead_of_text_build_order() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        ctx.tree
            .set_children(
                scene.root.id(),
                &[
                    scene.c.id(),
                    scene.wrap.id(),
                    scene.a.id(),
                    scene.editor.id(),
                    scene.standalone.id(),
                ],
            )
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        document.selection().select_all().unwrap();
        assert_eq!(
            document.selection().selected_text().as_deref(),
            Some("Gamma\nBeta\nAlpha")
        );
    });
}
#[test]
fn parent_text_policy_enables_a_button_but_a_link_still_requires_alt() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        ctx.provide_text_selection_style(
            scene.root.id(),
            TextSelectionStyle {
                user_select: Some(TextUserSelect::Text),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_text_selection_host(scene.c.id(), Some(TextSelectionHost::Button))
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        assert!(
            document.0.members.borrow()[&scene.c.id()]
                .policy
                .permits_pointer(ModifiersState::empty())
        );
        ctx.provide_text_selection_host(scene.c.id(), Some(TextSelectionHost::Link))
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        let policy = &document.0.members.borrow()[&scene.c.id()].policy;
        assert!(!policy.permits_pointer(ModifiersState::empty()));
        assert!(policy.permits_pointer(ModifiersState::ALT));
    });
}

#[test]
fn failed_construction_cannot_retire_a_different_later_document() {
    with_build_context(|ctx| {
        let first = Rect::build(ctx).unwrap();
        let second = Rect::build(ctx).unwrap();
        ctx.register_fallback_command(
            first.id(),
            &crate::Command::new("edit.select_all", "Existing Select all", |_| Ok(())),
        )
        .unwrap();
        assert!(TextSelectionDocument::new(ctx, first.as_ref()).is_err());
        let document = TextSelectionDocument::new(ctx, second.as_ref()).unwrap();
        ctx.remove(first.id()).unwrap();
        assert!(
            document.is_alive(),
            "A failed document's cleanup retired a later document"
        );
    });
}
#[test]
fn failed_construction_cannot_leave_a_partially_registered_copy_action() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        ctx.register_fallback_command(
            root.id(),
            &crate::Command::new("edit.select_all", "Existing Select all", |_| Ok(())),
        )
        .unwrap();
        assert!(TextSelectionDocument::new(ctx, root.as_ref()).is_err());
        assert!(
            ctx.register_fallback_command(
                root.id(),
                &crate::Command::new("edit.copy", "Application copy", |_| Ok(()))
            )
            .is_ok(),
            "A failed document left its earlier Copy registration behind"
        );
    });
}

#[test]
fn explicit_native_fragment_separators_preserve_empty_and_atomic_boundaries() {
    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        ctx.provide_text_selection_style(
            scene.b.id(),
            TextSelectionStyle {
                separator_before: Some("".into()),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_text_selection_style(
            scene.c.id(),
            TextSelectionStyle {
                separator_before: Some(super::super::TextSelectionSeparator::AfterText(
                    "\n".into(),
                )),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
        let selection = document.selection();
        selection.select_all().unwrap();
        assert_eq!(
            selection.selected_text().as_deref(),
            Some("AlphaBeta\nGamma")
        );
        selection
            .set_range(Some(range(scene.b.id(), 4, scene.c.id(), 2)))
            .unwrap();
        assert_eq!(selection.selected_text().as_deref(), Some("Ga"));
    });
}

#[test]
fn document_drag_on_native_label_text_keeps_the_click_eligible() {
    use crate::input::MouseButton;
    use crate::interaction::{PointerButtonChange, PointerButtonEvent, WindowPointer};

    with_build_context(|ctx| {
        let (mut scene, document) = setup(ctx);
        let text = scene.b.id();
        let group = document.selection();
        ctx.provide_text_selection_style(
            text,
            TextSelectionStyle {
                user_select: Some(TextUserSelect::Text),
                ..Default::default()
            },
        )
        .unwrap();

        for (host, child, suppress_click) in [
            (None, None, true),
            (Some(TextSelectionHost::Label), None, false),
            (
                Some(TextSelectionHost::Label),
                Some(TextSelectionHost::Button),
                true,
            ),
            (
                Some(TextSelectionHost::Label),
                Some(TextSelectionHost::Link),
                true,
            ),
            (None, None, true),
        ] {
            ctx.provide_text_selection_host(scene.wrap.id(), host)
                .unwrap();
            ctx.provide_text_selection_host(text, child).unwrap();
            settled_semantic_snapshot(scene.as_mut(), ctx, (360., 200.)).unwrap();
            group.set_range(None).unwrap();
            // Alt makes selectable link content eligible, but should not let it keep the click.
            let modifiers = ModifiersState::ALT;
            let held = [MouseButton::Left];
            let start = WindowPointer::new(
                glyph(&scene.b, false),
                Some(text),
                ctx.tree,
                &held,
                modifiers,
            );
            ctx.scene
                .pointer_button_observers
                .notify(
                    PointerButtonEvent {
                        pointer: start,
                        change: PointerButtonChange::Pressed {
                            button: MouseButton::Left,
                            first: true,
                        },
                    },
                    |_| true,
                )
                .unwrap();

            let suppressed = Cell::new(false);
            let end = glyph(&scene.b, true);
            let pointer = WindowPointer::new(end, Some(text), ctx.tree, &held, modifiers)
                .with_click_suppression(&suppressed);
            ctx.scene
                .pointer_observers
                .notify(pointer, |_| true)
                .unwrap();
            assert_eq!(group.selected_text().as_deref(), Some("Beta"));
            assert_eq!(
                suppressed.get(),
                suppress_click,
                "host {host:?}, child {child:?}"
            );

            let released = WindowPointer::new(end, Some(text), ctx.tree, &[], modifiers);
            ctx.scene
                .pointer_button_observers
                .notify(
                    PointerButtonEvent {
                        pointer: released,
                        change: PointerButtonChange::Released {
                            button: MouseButton::Left,
                            last: true,
                        },
                    },
                    |_| true,
                )
                .unwrap();
        }
    });
}
