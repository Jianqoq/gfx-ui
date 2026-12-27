use super::*;
use gfx_ui::{
    ids::ElementId,
    testing::{layout_node_count, pointer_handler_counts, with_build_context},
};

#[gfx_ui::macros::component(hierarchy: root)]
struct SetupRow {
    #[child]
    root: Rect,
}

impl ElementSetup for SetupRow {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = ();
    type EventArgs<'a> = (bool, &'a Cell<Option<ElementId>>);

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        (fail, id): Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        id.set(Some(self.id()));
        self.root.on_hovered(ctx, |_| Ok(()));
        if fail {
            return Err(
                anyhow::anyhow!("row setup rejected after registering its callback").into(),
            );
        }
        Ok(())
    }
}

#[test]
fn failed_item_setup_releases_unpublished_ownership_and_can_retry() {
    with_build_context(|ctx| {
        let mut dropdown = Dropdown::<Rect, SetupRow>::build(ctx).unwrap();
        let baseline = layout_node_count(ctx);
        let first = Cell::new(None);
        let second = Cell::new(None);
        for fail in [true, false] {
            let result = dropdown.setup_events(
                ctx,
                DropdownEventArgs {
                    item_args: vec![((), (), (), (false, &first)), ((), (), (), (fail, &second))],
                    transition: MotionPolicy::Instant,
                    pads: (0.0, 0.0, 0.0, 0.0),
                    show_below: true,
                },
            );
            assert_eq!(result.is_err(), fail);
            assert_eq!(dropdown.items().len(), if fail { 0 } else { 2 });
            assert_eq!(layout_node_count(ctx), baseline + if fail { 0 } else { 2 });
            for id in [first.get().unwrap(), second.get().unwrap()] {
                assert_eq!(pointer_handler_counts(ctx, id).hovered, usize::from(!fail));
            }
        }
    });
}
