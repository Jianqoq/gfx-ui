use super::*;
mod commands;
mod pointer;
mod source;
use crate::{
    build::Widget,
    elements::{Rect, Text},
    layout::StyleExt,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
#[crate::macros::component(hierarchy:root {a b c})]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    a: Text,
    #[child]
    b: Text,
    #[child]
    c: Text,
}
fn setup(
    ctx: &mut crate::build::BuildContext,
) -> (Box<Scene>, TextSelectionGroup, Vec<TextSelectionMember>) {
    let mut scene = Scene::build(ctx).unwrap();
    scene
        .root
        .width(px(300.))
        .height(px(80.))
        .flex_direction(flex_row());
    scene.a.text("Alpha".to_owned());
    scene.b.text("Nes🙂ted".to_owned());
    scene.c.text("Omega".to_owned());
    settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
    let members = vec![
        TextSelectionMember::new(scene.a.id(), scene.a.selection_handle(), ""),
        TextSelectionMember::new(scene.b.id(), scene.b.selection_handle(), "\n"),
        TextSelectionMember::new(scene.c.id(), scene.c.selection_handle(), "\n"),
    ];
    let group = TextSelectionGroup::default();
    group.replace_members(members.clone()).unwrap();
    (scene, group, members)
}
fn point(member: ElementId, index: usize) -> TextSelectionPoint {
    TextSelectionPoint {
        member,
        cursor: Cursor::new(0, index),
    }
}
fn range(a: ElementId, ai: usize, b: ElementId, bi: usize) -> TextGroupSelection {
    TextGroupSelection {
        anchor: point(a, ai),
        active: point(b, bi),
    }
}
#[test]
fn ranges_span_real_native_buffers_in_both_directions_and_only_invalidate_paint() {
    with_build_context(|ctx| {
        let (scene, group, members) = setup(ctx);
        let ids = [scene.a.id(), scene.b.id(), scene.c.id()];
        let selection = range(ids[0], 1, ids[1], 3);
        group.set_range(Some(selection)).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("lpha\nNes"));
        assert_eq!(
            members[0].selection.selected_text().as_deref(),
            Some("lpha")
        );
        assert_eq!(members[1].selection.selected_text().as_deref(), Some("Nes"));
        assert_eq!(members[2].selection.selected_text(), None);
        for id in ids {
            assert!(
                !ctx.tree.is_dirty(id).unwrap(),
                "selection changed text layout"
            );
        }
        group
            .set_range(Some(TextGroupSelection {
                anchor: selection.active,
                active: selection.anchor,
            }))
            .unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("lpha\nNes"));
        assert_eq!(members[0].selection.get().active(), Some(Cursor::new(0, 1)));
        group.set_range(Some(range(ids[0], 1, ids[2], 2))).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("lpha\nNes🙂ted\nOm"));
        group.set_range(Some(range(ids[1], 0, ids[1], 3))).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("Nes"));
        assert_eq!(members[0].selection.selected_text(), None);
        assert_eq!(members[2].selection.selected_text(), None);
        group.clear();
        assert_eq!(group.range(), None);
        assert!(
            members
                .iter()
                .all(|m| m.selection.selected_text().is_none())
        );
    });
}
#[test]
fn invalid_utf8_positions_and_duplicate_members_are_rejected_atomically() {
    with_build_context(|ctx| {
        let (scene, group, members) = setup(ctx);
        let valid = range(scene.a.id(), 1, scene.b.id(), 7);
        group.set_range(Some(valid)).unwrap();
        let selected = group.selected_text();
        assert!(
            group
                .set_range(Some(range(scene.a.id(), 1, scene.b.id(), 4)))
                .is_err()
        );
        let unknown = Rect::build(ctx).unwrap().id();
        assert!(
            group
                .set_range(Some(range(unknown, 0, scene.b.id(), 3)))
                .is_err()
        );
        assert_eq!(group.range(), Some(valid));
        assert_eq!(group.selected_text(), selected);
        assert!(
            group
                .replace_members(vec![members[0].clone(), members[0].clone()])
                .is_err()
        );
        let alias = TextSelectionMember::new(scene.c.id(), members[0].selection.clone(), "");
        assert!(
            group
                .replace_members(vec![members[0].clone(), alias])
                .is_err()
        );
        assert_eq!(group.selected_text(), selected);
    });
}
#[test]
fn membership_changes_preserve_live_endpoints_and_retire_removed_highlights() {
    with_build_context(|ctx| {
        let (scene, group, members) = setup(ctx);
        group
            .set_range(Some(range(scene.a.id(), 1, scene.c.id(), 2)))
            .unwrap();
        group
            .replace_members(vec![
                members[2].clone(),
                members[1].clone(),
                members[0].clone(),
            ])
            .unwrap();
        // The break before Alpha belongs to this authored order, not its old index.
        assert_eq!(group.selected_text().as_deref(), Some("ega\nNes🙂tedA"));
        group
            .replace_members(vec![members[1].clone(), members[2].clone()])
            .unwrap();
        assert_eq!(group.range(), None);
        assert!(
            members
                .iter()
                .all(|m| m.selection.selected_text().is_none())
        );
        group.select_all().unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("Nes🙂ted\nOmega"));
        drop(group);
        assert!(
            members
                .iter()
                .all(|m| m.selection.selected_text().is_none())
        );
    });
}
#[test]
fn reentrant_publication_cannot_restore_a_retired_range() {
    with_build_context(|ctx| {
        let (scene, group, members) = setup(ctx);
        let current = group.clone();
        let _watch = members[0].selection.watch(move |selection| {
            if selection.has_range() {
                current.clear();
            }
        });
        group
            .set_range(Some(range(scene.a.id(), 1, scene.c.id(), 2)))
            .unwrap();
        assert_eq!(group.range(), None);
        assert!(
            members
                .iter()
                .all(|m| m.selection.selected_text().is_none())
        );
        assert!(members.iter().all(|m| !m.selection.is_visible()));
    });
}
#[test]
fn empty_and_collapsed_groups_copy_no_text() {
    let group = TextSelectionGroup::default();
    group.select_all().unwrap();
    assert_eq!(group.range(), None);
    assert_eq!(group.selected_text(), None);
    with_build_context(|ctx| {
        let (scene, group, _) = setup(ctx);
        group
            .set_range(Some(range(scene.a.id(), 2, scene.a.id(), 2)))
            .unwrap();
        assert_eq!(group.selected_text(), None);
        group.replace_members(vec![]).unwrap();
        assert_eq!(group.range(), None);
    });
}

#[test]
fn adding_unrelated_members_does_not_republish_unchanged_leaf_ranges() {
    with_build_context(|ctx| {
        let (scene, group, mut members) = setup(ctx);
        group
            .set_range(Some(range(scene.a.id(), 1, scene.b.id(), 3)))
            .unwrap();
        let publications = Rc::new(Cell::new(0));
        let count = publications.clone();
        let _watch = members[0]
            .selection
            .watch(move |_| count.set(count.get() + 1));
        let mut extra = Text::build(ctx).unwrap();
        extra.text("Extra".to_owned());
        settled_semantic_snapshot(extra.as_mut(), ctx, (100., 30.)).unwrap();
        members.push(TextSelectionMember::new(
            extra.id(),
            extra.selection_handle(),
            "\n",
        ));
        group.replace_members(members).unwrap();
        assert_eq!(
            publications.get(),
            0,
            "membership refresh collapsed and rebuilt an unchanged range"
        );
        assert_eq!(group.selected_text().as_deref(), Some("lpha\nNes"));
    });
}
#[test]
fn native_hits_and_source_changes_reuse_prepared_buffers_and_reconcile_invalid_endpoints() {
    with_build_context(|ctx| {
        let (mut scene, group, members) = setup(ctx);
        let glyph = scene
            .a
            .range_rects(TextSelection::new(
                Some(Cursor::new(0, 0)),
                Some(Cursor::new(0, 1)),
            ))
            .unwrap()[0];
        let p = group
            .point_at(scene.a.id(), glyph.0 + 0.1, glyph.1 + glyph.3 / 2.)
            .unwrap()
            .unwrap();
        assert_eq!((p.cursor.line, p.cursor.index), (0, 0));
        group
            .set_range(Some(range(scene.a.id(), 4, scene.b.id(), 3)))
            .unwrap();
        let selected = group.range();
        assert!(group.point_at(scene.a.id(), f32::NAN, 0.).is_err());
        assert_eq!(group.range(), selected);
        scene.a.text("A".to_owned());
        settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
        group.reconcile();
        assert_eq!(group.range(), None);
        assert!(
            members
                .iter()
                .all(|m| m.selection.selected_text().is_none())
        );
        scene.a.text("one\r\ntwo".to_owned());
        settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
        group
            .set_range(Some(range(scene.a.id(), 0, scene.b.id(), 3)))
            .unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("one\ntwo\nNes"));
    });
}

#[test]
fn reentrant_clear_retires_highlights_from_the_previous_disjoint_range() {
    with_build_context(|ctx| {
        let (scene, group, members) = setup(ctx);
        group
            .set_range(Some(range(scene.c.id(), 0, scene.c.id(), 3)))
            .unwrap();
        let current = group.clone();
        let _watch = members[0].selection.watch(move |selection| {
            if selection.has_range() {
                current.clear();
            }
        });
        group
            .set_range(Some(range(scene.a.id(), 0, scene.a.id(), 3)))
            .unwrap();
        assert_eq!(group.range(), None);
        assert!(
            members
                .iter()
                .all(|m| m.selection.selected_text().is_none()),
            "a superseded projection left the old disjoint range painted"
        );
    });
}

#[test]
fn conditional_separators_belong_to_selected_content_and_not_empty_boundaries() {
    with_build_context(|ctx| {
        let (scene, group, mut members) = setup(ctx);
        members[1].separator_before = TextSelectionSeparator::AfterText("\n".to_owned());
        group.replace_members(members).unwrap();
        for (ai, bi, expected) in [(5, 0, ""), (5, 3, "Nes"), (4, 0, "a\n"), (4, 3, "a\nNes")] {
            let selection = range(scene.a.id(), ai, scene.b.id(), bi);
            group.set_range(Some(selection)).unwrap();
            assert_eq!(group.selected_text().as_deref().unwrap_or(""), expected);
            assert_eq!(group.has_selection(), !expected.is_empty());
            group
                .set_range(Some(TextGroupSelection {
                    anchor: selection.active,
                    active: selection.anchor,
                }))
                .unwrap();
            assert_eq!(group.selected_text().as_deref().unwrap_or(""), expected);
            assert_eq!(group.has_selection(), !expected.is_empty());
        }
    });
}
