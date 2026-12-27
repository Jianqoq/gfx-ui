use super::*;
use crate::elements::text::selection::PointerPress;
use crate::input::ModifiersState;
use std::time::{Duration, Instant};

fn hit(text: &Text, line: usize, index: usize) -> (f32, f32) {
    let buffer = text.get_buffer();
    let source = buffer.lines[line].text();
    let (start, end, at_end) = if index == source.len() {
        (source.char_indices().last().unwrap().0, index, true)
    } else {
        (
            index,
            index + source[index..].chars().next().unwrap().len_utf8(),
            false,
        )
    };
    drop(buffer);
    let rect = text
        .range_rects(TextSelection::new(
            Some(Cursor::new(line, start)),
            Some(Cursor::new(line, end)),
        ))
        .unwrap()[0];
    (
        if at_end {
            rect.0 + rect.2 - 0.05
        } else {
            rect.0 + 0.05
        },
        rect.1 + rect.3 / 2.,
    )
}
fn press(
    group: &TextSelectionGroup,
    text: &Text,
    index: usize,
    at: Instant,
    modifiers: ModifiersState,
) {
    let (x, y) = hit(text, 0, index);
    assert!(
        group
            .pointer_pressed_at(text.id(), PointerPress { at, x, y }, modifiers, None)
            .unwrap()
    );
}
fn words(
    ctx: &mut crate::build::BuildContext,
) -> (Box<Scene>, TextSelectionGroup, Vec<TextSelectionMember>) {
    let (mut scene, group, members) = setup(ctx);
    scene.a.text("one two".to_owned());
    scene.b.text("three four".to_owned());
    settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
    group.reconcile();
    (scene, group, members)
}

#[test]
fn actual_glyph_drag_crosses_buffers_in_both_directions_without_relayout() {
    with_build_context(|ctx| {
        let (scene, group, members) = setup(ctx);
        let start = Instant::now();
        press(&group, &scene.a, 1, start, ModifiersState::empty());
        let (x, y) = hit(&scene.b, 0, 3);
        assert!(group.pointer_moved(scene.b.id(), x, y).unwrap());
        assert_eq!(group.selected_text().as_deref(), Some("lpha\nNes"));
        let (x, y) = hit(&scene.a, 0, 0);
        group.pointer_moved(scene.a.id(), x, y).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("A"));
        assert!(members.iter().all(|m| !ctx.tree.is_dirty(m.id).unwrap()));
        group.pointer_released();
        let selected = group.range();
        assert!(!group.pointer_moved(scene.c.id(), x, y).unwrap());
        assert_eq!(group.range(), selected);
    });
}

#[test]
fn shift_press_keeps_the_original_group_anchor_and_drag_can_reverse_past_it() {
    with_build_context(|ctx| {
        let (scene, group, _) = setup(ctx);
        group
            .set_range(Some(range(scene.b.id(), 3, scene.b.id(), 7)))
            .unwrap();
        press(&group, &scene.a, 1, Instant::now(), ModifiersState::SHIFT);
        let selected = group.range().unwrap();
        assert_eq!(selected.anchor.member, scene.b.id());
        assert_eq!(selected.anchor.cursor.index, 3);
        assert_eq!(group.selected_text().as_deref(), Some("lpha\nNes"));
        let (x, y) = hit(&scene.c, 0, 2);
        group.pointer_moved(scene.c.id(), x, y).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("🙂ted\nOm"));
    });
}

#[test]
fn word_drag_keeps_whole_words_across_members_and_reverses_from_the_origin_end() {
    with_build_context(|ctx| {
        let (scene, group, _) = words(ctx);
        let now = Instant::now();
        press(&group, &scene.a, 5, now, ModifiersState::empty());
        group.pointer_released();
        press(
            &group,
            &scene.a,
            5,
            now + Duration::from_millis(20),
            ModifiersState::empty(),
        );
        assert_eq!(group.selected_text().as_deref(), Some("two"));
        let (x, y) = hit(&scene.b, 0, 7);
        group.pointer_moved(scene.b.id(), x, y).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("two\nthree four"));
        let (x, y) = hit(&scene.a, 0, 1);
        group.pointer_moved(scene.a.id(), x, y).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("one two"));
        assert_eq!(group.range().unwrap().anchor.cursor.index, 7);
        assert_eq!(group.range().unwrap().active.cursor.index, 0);
    });
}

#[test]
fn third_press_selects_a_logical_line_and_line_drag_retains_that_granularity() {
    with_build_context(|ctx| {
        let (mut scene, group, _) = words(ctx);
        scene.b.text("three\nfour".to_owned());
        settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
        group.reconcile();
        let now = Instant::now();
        for step in 0..3 {
            press(
                &group,
                &scene.a,
                1,
                now + Duration::from_millis(step * 20),
                ModifiersState::empty(),
            );
            if step < 2 {
                group.pointer_released();
            }
        }
        assert_eq!(group.selected_text().as_deref(), Some("one two"));
        let (x, y) = hit(&scene.b, 1, 2);
        group.pointer_moved(scene.b.id(), x, y).unwrap();
        assert_eq!(
            group.selected_text().as_deref(),
            Some("one two\nthree\nfour")
        );
    });
}

#[test]
fn invalid_hits_are_atomic_and_programmatic_changes_supersede_a_live_drag() {
    with_build_context(|ctx| {
        let (scene, group, _) = setup(ctx);
        press(&group, &scene.a, 1, Instant::now(), ModifiersState::empty());
        let before = group.0.pointer.get();
        let selected = group.range();
        assert!(group.pointer_moved(scene.a.id(), f32::NAN, 0.).is_err());
        assert!(
            group
                .pointer_moved(ElementId::new(u64::MAX), 0., 0.)
                .is_err()
        );
        assert_eq!(group.0.pointer.get(), before);
        assert_eq!(group.range(), selected);
        group
            .set_range(Some(range(scene.c.id(), 0, scene.c.id(), 3)))
            .unwrap();
        let (x, y) = hit(&scene.b, 0, 2);
        assert!(!group.pointer_moved(scene.b.id(), x, y).unwrap());
        assert_eq!(group.selected_text().as_deref(), Some("Ome"));
    });
}

#[test]
fn reentrant_cancellation_during_range_publication_cannot_restart_the_drag() {
    with_build_context(|ctx| {
        let (scene, group, members) = setup(ctx);
        let nested = group.clone();
        let _watch = members[0].selection.watch(move |range| {
            if range.has_range() {
                nested.pointer_cancelled();
            }
        });
        press(&group, &scene.a, 1, Instant::now(), ModifiersState::empty());
        let (x, y) = hit(&scene.b, 0, 2);
        group.pointer_moved(scene.b.id(), x, y).unwrap();
        let selected = group.range();
        assert!(!group.pointer_moved(scene.b.id(), x, y).unwrap());
        assert_eq!(group.range(), selected);
    });
}

#[test]
fn a_word_rule_replacing_itself_cannot_publish_the_retired_rule_result() {
    with_build_context(|ctx| {
        let (scene, group, members) = words(ctx);
        let now = Instant::now();
        press(&group, &scene.a, 1, now, ModifiersState::empty());
        group.pointer_released();
        let rule_owner = members[0].selection.clone();
        members[0]
            .selection
            .set_word_selection_rule(move |_: &str, _: usize| {
                rule_owner.set_word_selection_rule(|_: &str, _: usize| Some(0..3));
                Some(0..3)
            });
        let before = group.range();
        let (x, y) = hit(&scene.a, 0, 1);
        assert!(
            !group
                .pointer_pressed_at(
                    scene.a.id(),
                    PointerPress {
                        at: now + Duration::from_millis(20),
                        x,
                        y,
                    },
                    ModifiersState::empty(),
                    None,
                )
                .unwrap()
        );
        assert_eq!(group.range(), before);
    });
}

#[test]
fn a_word_rule_editing_its_source_cannot_publish_the_retired_text_range() {
    with_build_context(|ctx| {
        let (scene, group, members) = words(ctx);
        let now = Instant::now();
        press(&group, &scene.a, 1, now, ModifiersState::empty());
        group.pointer_released();
        let source = members[0].selection.buffer.clone();
        members[0]
            .selection
            .set_word_selection_rule(move |_: &str, _: usize| {
                source.borrow_mut().set_text(
                    "changed",
                    &cosmic_text::Attrs::new(),
                    cosmic_text::Shaping::Advanced,
                    None,
                );
                // Even an invalid answer belongs to the retired source, not the new buffer.
                Some(0..999)
            });
        let before = group.range();
        let (x, y) = hit(&scene.a, 0, 1);
        assert!(
            !group
                .pointer_pressed_at(
                    scene.a.id(),
                    PointerPress {
                        at: now + Duration::from_millis(20),
                        x,
                        y
                    },
                    ModifiersState::empty(),
                    None,
                )
                .unwrap()
        );
        assert_eq!(group.range(), before);
        assert_eq!(
            members[0].selection.buffer.borrow().lines[0].text(),
            "changed"
        );
    });
}

#[test]
fn custom_word_rule_reconfiguration_wins_and_invalid_ranges_do_not_advance_clicks() {
    with_build_context(|ctx| {
        let (scene, group, members) = words(ctx);
        let now = Instant::now();
        press(&group, &scene.a, 1, now, ModifiersState::empty());
        group.pointer_released();
        members[0]
            .selection
            .set_word_selection_rule(|_: &str, _: usize| Some(1..999));
        let before = group.range();
        let (x, y) = hit(&scene.a, 0, 1);
        assert!(
            group
                .pointer_pressed_at(
                    scene.a.id(),
                    PointerPress {
                        at: now + Duration::from_millis(20),
                        x,
                        y
                    },
                    ModifiersState::empty(),
                    None,
                )
                .is_err()
        );
        assert_eq!(group.range(), before);
        let nested = group.clone();
        let replacement = scene.c.id();
        members[0]
            .selection
            .set_word_selection_rule(move |_: &str, _: usize| {
                nested
                    .set_range(Some(range(replacement, 0, replacement, 2)))
                    .unwrap();
                Some(0..3)
            });
        assert!(
            !group
                .pointer_pressed_at(
                    scene.a.id(),
                    PointerPress {
                        at: now + Duration::from_millis(40),
                        x,
                        y
                    },
                    ModifiersState::empty(),
                    None,
                )
                .unwrap()
        );
        assert_eq!(group.selected_text().as_deref(), Some("Om"));
    });
}
