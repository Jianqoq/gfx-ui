use super::*;
use crate::{
    build::{BuildContext, Widget},
    elements::Rect,
    interaction::touch::TouchFrameContact,
    testing::with_build_context,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

fn send(ctx: &mut BuildContext, frame: u32, contacts: &[(u32, TouchPhase, f32, f32)]) {
    ctx.scene
        .touch_frame_at::<Rect>(
            ctx.tree,
            None,
            TouchFrame {
                id: frame,
                reported_id: contacts[0].0,
                contacts: contacts
                    .iter()
                    .map(|&(id, phase, x, y)| TouchFrameContact {
                        id,
                        phase,
                        position: (x, y),
                    })
                    .collect(),
                sample_time: Some(Duration::from_millis(u64::from(frame))),
            },
            ModifiersState::empty(),
        )
        .unwrap();
}

#[test]
fn touch_frames_publish_one_centroid_and_rebase_contact_changes() {
    with_build_context(|ctx| {
        use TouchPhase::*;
        let owner = Rect::build(ctx).unwrap();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let received = seen.clone();
        ctx.touch_sequence_observer(owner.id(), move |event| {
            received.borrow_mut().push((
                event.phase,
                event.position,
                event.active_contacts(),
                event.contacts_changed(),
                event.sample_time().map(|time| time.as_millis()),
                event.contact(),
            ));
            Ok(())
        })
        .unwrap()
        .set_enabled(true);
        send(ctx, 0, &[(7, Moved, 95., 95.)]);
        send(ctx, 1, &[(7, Started, 40., 40.)]);
        assert!(seen.borrow()[0].5.claim());
        send(ctx, 2, &[(7, Moved, 40., 30.), (8, Started, 60., 30.)]);
        let opposite = [(8, Moved, 60., 40.), (7, Moved, 40., 20.)];
        send(ctx, 3, &opposite);
        send(ctx, 3, &opposite);
        send(ctx, 4, &[(7, Ended, 40., 20.), (8, Moved, 60., 40.)]);
        ctx.scene.cancel_touch_sequence(ctx.tree, Some(7)).unwrap();
        assert!(ctx.scene.suppress_promoted_touch_click());
        send(ctx, 5, &[(8, Moved, 60., 20.)]);
        send(ctx, 6, &[(8, Ended, 60., 20.)]);
        assert!(ctx.scene.suppress_promoted_touch_click());
        assert!(!seen.borrow()[0].5.claim());
        send(ctx, 7, &[(11, Started, 50., 10.)]);
        assert!(!ctx.scene.suppress_promoted_touch_click());
        send(ctx, 8, &[(11, Cancelled, 2., 1.)]);
        assert!(!seen.borrow()[6].5.claim());
        assert_eq!(
            seen.borrow()
                .iter()
                .map(|event| (event.0, event.1, event.2, event.3, event.4))
                .collect::<Vec<_>>(),
            [
                (Started, (40., 40.), 1, false, Some(1)),
                (Moved, (50., 30.), 2, true, Some(2)),
                (Moved, (50., 30.), 2, false, Some(3)),
                (Moved, (60., 40.), 1, true, Some(4)),
                (Moved, (60., 20.), 1, false, Some(5)),
                (Ended, (60., 20.), 0, false, Some(6)),
                (Started, (50., 10.), 1, false, Some(7)),
                (Cancelled, (50., 10.), 0, false, None),
            ]
        );
    });
}

#[test]
fn active_touch_points_keep_their_own_origins_across_contact_changes() {
    with_build_context(|ctx| {
        use TouchPhase::*;
        let owner = Rect::build(ctx).unwrap();
        let points = Rc::new(RefCell::new(Vec::new()));
        let reporter = Rc::new(RefCell::new(None));
        let releases = Rc::new(RefCell::new(Vec::new()));
        let observed = points.clone();
        let reported = reporter.clone();
        let released = releases.clone();
        ctx.touch_sequence_observer(owner.id(), move |event| {
            observed.replace(event.points().to_vec());
            reported.replace(event.reported_id());
            released.replace(event.released_ids().to_vec());
            Ok(())
        })
        .unwrap()
        .set_enabled(true);
        let point = |id, origin, previous_position, position| crate::interaction::TouchPoint {
            id,
            origin,
            previous_position,
            position,
        };
        send(ctx, 1, &[(7, Started, 40., 40.)]);
        send(ctx, 2, &[(7, Moved, 40., 30.), (3, Started, 60., 30.)]);
        assert_eq!(*reporter.borrow(), Some(7));
        assert_eq!(
            *points.borrow(),
            [
                point(3, (60., 30.), (60., 30.), (60., 30.)),
                point(7, (40., 40.), (40., 40.), (40., 30.)),
            ]
        );
        send(ctx, 3, &[(3, Moved, 60., 20.), (7, Ended, 41., 30.)]);
        assert_eq!(*reporter.borrow(), Some(3));
        assert_eq!(*releases.borrow(), [7]);
        assert_eq!(
            *points.borrow(),
            [point(3, (60., 30.), (60., 30.), (60., 20.))]
        );
        send(ctx, 4, &[(3, Moved, 60., 19.), (7, Started, 50., 25.)]);
        assert_eq!(
            *points.borrow(),
            [
                point(3, (60., 30.), (60., 20.), (60., 19.)),
                point(7, (50., 25.), (50., 25.), (50., 25.)),
            ]
        );
        send(ctx, 5, &[(3, Ended, 60., 19.), (7, Ended, 50., 25.)]);
        assert!(points.borrow().is_empty());
        assert_eq!(*reporter.borrow(), None);
        assert_eq!(*releases.borrow(), [3, 7]);
        send(ctx, 6, &[(9, Started, 60., 19.)]);
        assert!(releases.borrow().is_empty());
        send(ctx, 7, &[(9, Cancelled, 60., 19.)]);
        assert!(releases.borrow().is_empty());
    });
}

#[test]
fn the_release_retires_a_claim_even_when_its_last_observer_disables() {
    with_build_context(|ctx| {
        use TouchPhase::*;
        let owner = Rect::build(ctx).unwrap();
        let claim = Rc::new(RefCell::new(None));
        let observed = claim.clone();
        let observer = ctx
            .touch_sequence_observer(owner.id(), move |event| {
                assert_eq!(event.phase, Started);
                observed.replace(Some(event.contact()));
                Ok(())
            })
            .unwrap();
        observer.set_enabled(true);
        send(ctx, 1, &[(7, Started, 40., 40.)]);
        let first = claim.borrow().as_ref().unwrap().clone();
        assert!(first.claim());
        observer.set_enabled(false);
        send(ctx, 2, &[(7, Ended, 40., 40.)]);
        assert!(!first.claim());
        assert!(ctx.scene.suppress_promoted_touch_click());
        send(ctx, 3, &[(8, Started, 50., 30.)]);
        assert!(!ctx.scene.suppress_promoted_touch_click());
        send(ctx, 4, &[(8, Ended, 50., 30.)]);
        observer.set_enabled(true);
        send(ctx, 5, &[(9, Started, 50., 30.)]);
        assert!(claim.borrow().as_ref().unwrap().claim());
    });
}
