use std::{cell::Cell, rc::Rc};

use gfx_ui::{elements::ScrollControllerY, ids::ElementId, scene::event_ctx::EventCtx};

#[derive(Clone, Default)]
pub(crate) struct PendingVerticalReveal(Rc<Cell<Option<usize>>>);

impl PendingVerticalReveal {
    pub(crate) fn request(&self, index: Option<usize>) {
        self.0.set(index);
    }

    pub(crate) fn take_for_layout(&self, open: bool) -> Option<usize> {
        // A row's hover styling can itself cause a layout notification. Consume only an explicit
        // opening/navigation request instead of treating the latest pointer highlight as one.
        if open {
            self.0.take()
        } else {
            self.0.set(None);
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinearMove {
    Previous,
    Next,
    First,
    Last,
}

/// Find the first accepted item in deterministic visual order.
///
/// Previous/next wrap and offer the current item last, which keeps a one-item collection stable
/// while still allowing unavailable entries to be skipped. First/last do not wrap because their
/// requested endpoint already defines the search direction.
pub(crate) fn find_linear_target(
    movement: LinearMove,
    current: Option<usize>,
    count: usize,
    mut accepts: impl FnMut(usize) -> bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }

    match movement {
        LinearMove::First => (0..count).find(|index| accepts(*index)),
        LinearMove::Last => (0..count).rev().find(|index| accepts(*index)),
        LinearMove::Next => {
            let start = current
                .filter(|index| *index < count)
                .map_or(0, |index| if index + 1 == count { 0 } else { index + 1 });
            (0..count)
                .map(|offset| (start + offset) % count)
                .find(|index| accepts(*index))
        }
        LinearMove::Previous => {
            let start = current
                .filter(|index| *index < count)
                .map_or(
                    count - 1,
                    |index| if index == 0 { count - 1 } else { index - 1 },
                );
            (0..count)
                .map(|offset| (start + count - offset) % count)
                .find(|index| accepts(*index))
        }
    }
}

pub(crate) fn ensure_vertical_item_visible<E>(
    ctx: &mut EventCtx<E>,
    item: ElementId,
    scroll: &ScrollControllerY,
    stable_viewport_height: f32,
) -> anyhow::Result<()> {
    let item_layout = ctx.taffy_layout(item)?;
    // Dropdown panels are translated portals: the panel's stored global position precedes its
    // affine, while child positions inherit that affine. Comparing those global positions mixes
    // coordinate spaces and turns the portal translation into a bogus scroll delta. Linear items
    // are direct list children, so their local layout coordinates avoid every portal transform.
    let item_y = item_layout.location.y;
    let item_height = item_layout.size.height;
    let viewport_y = scroll.offset();
    // The outer panel height also animates during reveal. Callers provide the final inner viewport
    // so early pointer or keyboard input does not use a transient height.
    let viewport_height = stable_viewport_height;
    if let Some(offset) = visibility_offset(viewport_y, viewport_height, item_y, item_height)? {
        scroll.set_offset(offset)?;
    }
    Ok(())
}

fn visibility_offset(
    current_offset: f32,
    viewport_height: f32,
    item_y: f32,
    item_height: f32,
) -> anyhow::Result<Option<f32>> {
    Ok(crate::devtools::widgets::geometry::reveal_offset(
        current_offset,
        current_offset,
        viewport_height,
        item_y,
        item_height,
    )?
    .map(|offset| offset.clamp(0.0, f64::from(f32::MAX)) as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_wraps_and_skips_unavailable_items() {
        assert_eq!(
            find_linear_target(LinearMove::Next, Some(3), 4, |index| index == 1),
            Some(1)
        );
        assert_eq!(
            find_linear_target(LinearMove::Previous, Some(0), 4, |index| index == 2),
            Some(2)
        );
        assert_eq!(
            find_linear_target(LinearMove::Next, Some(1), 3, |index| index == 1),
            Some(1)
        );
    }

    #[test]
    fn boundaries_search_only_toward_the_requested_endpoint() {
        assert_eq!(
            find_linear_target(LinearMove::First, Some(2), 4, |index| index >= 2),
            Some(2)
        );
        assert_eq!(
            find_linear_target(LinearMove::Last, Some(1), 4, |index| index <= 1),
            Some(1)
        );
        assert_eq!(
            find_linear_target(LinearMove::First, None, 0, |_| true),
            None
        );
        assert_eq!(
            find_linear_target(LinearMove::Next, None, 3, |_| false),
            None
        );
    }

    #[test]
    fn stable_viewport_geometry_does_not_scroll_an_item_visible_after_opening() {
        assert_eq!(visibility_offset(0.0, 152.0, 114.0, 38.0).unwrap(), None);
        assert_eq!(
            visibility_offset(0.0, 111.0, 114.0, 38.0).unwrap(),
            Some(41.0)
        );
        assert_eq!(visibility_offset(-12.0, 100.0, 20.0, 10.0).unwrap(), None);
        assert_eq!(
            visibility_offset(0.0, f32::MAX, f32::MAX, f32::MAX).unwrap(),
            Some(f32::MAX)
        );
        assert_eq!(visibility_offset(42.0, 0.0, 114.0, 38.0).unwrap(), None);
        assert!(visibility_offset(0.0, -1.0, 114.0, 38.0).is_err());
        assert!(visibility_offset(0.0, 0.0, f32::NAN, 38.0).is_err());
    }

    #[test]
    fn layout_reveal_is_consumed_once_and_does_not_follow_pointer_highlight() {
        let reveal = PendingVerticalReveal::default();
        reveal.request(Some(2));

        assert_eq!(reveal.take_for_layout(true), Some(2));
        assert_eq!(reveal.take_for_layout(true), None);
    }

    #[test]
    fn closing_discards_a_pending_layout_reveal() {
        let reveal = PendingVerticalReveal::default();
        reveal.request(Some(2));

        assert_eq!(reveal.take_for_layout(false), None);
        assert_eq!(reveal.take_for_layout(true), None);
    }
}
