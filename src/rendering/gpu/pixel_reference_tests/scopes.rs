//! Absolute reference replacement, early returns and independent portal traversal.
use crate::{
    build::{BuildContext, Recording, RecordingStop, SceneInfo, Widget},
    core::RenderCtx,
    elements::Rect,
};
use peniko::kurbo::Affine;

pub(super) fn verify(ctx: &mut RenderCtx<'_>, root: &mut Rect) {
    use crate::elements::PixelSnapReference;
    let outer = Affine::translate((12.13, 17.27));
    let inner = Affine::scale(0.997);
    ctx.with_pixel_snap_reference(outer, |ctx| {
        assert_eq!(
            ctx.pixel_snap_reference,
            Some(PixelSnapReference::between(Affine::IDENTITY, outer).unwrap())
        );
        let result: Result<(), &str> = ctx
            .with_pixel_snap_reference(inner, |ctx| {
                assert_eq!(
                    ctx.pixel_snap_reference,
                    Some(PixelSnapReference::between(Affine::IDENTITY, inner).unwrap())
                );
                assert!(
                    ctx.with_pixel_snap_reference(Affine::scale(f64::NAN), |_| panic!(
                        "invalid callback invoked"
                    ))
                    .is_err()
                );
                assert_eq!(
                    ctx.pixel_snap_reference,
                    Some(PixelSnapReference::between(Affine::IDENTITY, inner).unwrap())
                );
                Err("recording stopped")
            })
            .unwrap();
        assert!(result.is_err());
        let stopped: Recording = ctx
            .with_pixel_snap_reference(inner, |_| {
                Recording::Break(crate::build::RecordingStop::Error(
                    anyhow::anyhow!("recording failed").into(),
                ))
            })
            .unwrap();
        assert!(matches!(stopped, Recording::Break(_)));
        assert_eq!(
            ctx.pixel_snap_reference,
            Some(PixelSnapReference::between(Affine::IDENTITY, outer).unwrap())
        );
        let shifted = Affine::translate((13.25, -17.5)) * Affine::scale(1.25);
        ctx.with_pixel_snap_reference_between(shifted, shifted * inner, |ctx| {
            assert_eq!(
                ctx.pixel_snap_reference,
                Some(PixelSnapReference::between(shifted, shifted * inner).unwrap())
            );
        })
        .unwrap();
        assert_eq!(
            ctx.pixel_snap_reference,
            Some(PixelSnapReference::between(Affine::IDENTITY, outer).unwrap())
        );
        let mut portal = PortalProbe(root);
        assert!(matches!(
            ctx.render_widget_portals(&mut portal),
            Recording::Break(_)
        ));
        assert_eq!(
            ctx.pixel_snap_reference,
            Some(PixelSnapReference::between(Affine::IDENTITY, outer).unwrap())
        );
        let previous = ctx.portal_owners_present;
        ctx.portal_owners_present = true;
        let result = ctx.render_widget_tree(&mut portal);
        ctx.portal_owners_present = previous;
        assert!(matches!(result, Recording::Break(_)));
        assert_eq!(
            ctx.pixel_snap_reference,
            Some(PixelSnapReference::between(Affine::IDENTITY, outer).unwrap())
        );
    })
    .unwrap();
    assert!(ctx.pixel_snap_reference.is_none());
}

struct PortalProbe<'a>(&'a mut Rect);
impl Widget for PortalProbe<'_> {
    const HAS_PORTALS: bool = true;
    fn build(_: &mut BuildContext<'_>) -> crate::errors::Result<Box<Self>> {
        Err(anyhow::anyhow!("a borrowed portal probe requires an existing laid-out root").into())
    }
    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&crate::interaction::spatial_index::ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.0.hit_test(result, pos, clip)
    }
    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.0.contains_point(pos)
    }
    fn root(&self) -> &impl Widget {
        &*self.0
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        &mut *self.0
    }
    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext<'_>,
        visible: bool,
    ) -> crate::errors::Result<bool> {
        self.0.before_compute_layout(ctx, visible)
    }
    fn after_compute_layout(
        &mut self,
        ctx: &mut crate::app::SceneCtx<'_>,
    ) -> crate::errors::Result<SceneInfo> {
        self.0.after_compute_layout(ctx)
    }
    fn render(&mut self, _: &mut RenderCtx<'_>) -> Recording {
        Recording::Continue(())
    }
    fn render_portals(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        assert!(
            ctx.pixel_snap_reference.is_none(),
            "root portals must not inherit a moving page's fitting reference"
        );
        Recording::Break(RecordingStop::Error(
            anyhow::anyhow!("portal recording stopped").into(),
        ))
    }
    fn drop_widget(&mut self, ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        self.0.drop_widget(ctx)
    }
    fn drop_events(&mut self, ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        self.0.drop_events(ctx)
    }
    fn drop_animations(&mut self, ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        self.0.drop_animations(ctx)
    }
}
