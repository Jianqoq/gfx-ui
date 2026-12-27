use super::*;
use super::{
    layout_overrides::{LayoutEdit, LayoutOverrides},
    layout_snapshot::{
        computed_style, dimension_reading, length_reading, placement_reading,
        template_tracks_reading, track_reading, tracks_reading,
    },
    session::{StyleOverrideEntry, TargetWake},
    target::{OverlayKind, refresh_geometry},
    tree::{cached_tree_lookup, describe_tree, reconcile_selection_from_tree, short_type_name},
};
use crate::{
    build::Widget,
    elements::{Rect as ElementRect, Text as ElementText},
    ids::ElementId,
    layout::{LayoutTree, StyleExt, layout_style::Style},
    testing::with_build_context,
    var::{State, StateCell},
    window::platform_window::PlatformWindowId,
};
use rustc_hash::FxHashMap;
use std::{cell::Cell, rc::Rc, sync::Weak as ArcWeak};
use taffy::{Dimension, LengthPercentage};

mod grid;
mod inspection;
mod layout;
mod override_lifecycle;
mod schema;
mod session;
mod style;
mod tree;

#[derive(crate::macros::WidgetTrace)]
struct TraceRows {
    #[widget_trace]
    root: Box<ElementRect>,
    // Widget builders return boxed elements and WidgetTrace traverses that owning shape.
    #[allow(clippy::vec_box)]
    #[widget_trace]
    rows: Vec<Box<ElementRect>>,
}

impl Widget for TraceRows {
    fn root(&self) -> &impl Widget {
        self.root.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.root.as_mut()
    }

    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&crate::interaction::spatial_index::ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.root.hit_test(result, pos, clip_region)
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.root.contains_point(pos)
    }

    fn build(build_context: &mut crate::build::BuildContext) -> crate::errors::Result<Box<Self>> {
        let root = ElementRect::build(build_context)?;
        let rows = vec![
            ElementRect::build(build_context)?,
            ElementRect::build(build_context)?,
        ];
        for row in &rows {
            build_context.add_child(root.id(), row.id())?;
        }
        Ok(Box::new(Self { root, rows }))
    }

    fn before_compute_layout(
        &mut self,
        build_context: &mut crate::build::BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.root
            .before_compute_layout(build_context, parent_visible)
    }

    fn after_compute_layout(
        &mut self,
        ctx: &mut crate::scene::scene_ctx::SceneCtx,
    ) -> crate::errors::Result<crate::build::SceneInfo> {
        self.root.after_compute_layout(ctx)
    }

    fn render(&mut self, ctx: &mut crate::core::RenderCtx<'_>) -> crate::build::Recording {
        self.root.render(ctx)
    }

    fn drop_widget(
        &mut self,
        build_context: &mut crate::build::BuildContext,
    ) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.root.drop_widget(build_context));
        for row in &mut self.rows {
            errors.record(row.drop_widget(build_context));
        }
        errors.finish()
    }

    fn drop_events(
        &mut self,
        build_context: &mut crate::build::BuildContext,
    ) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.root.drop_events(build_context));
        for row in &mut self.rows {
            errors.record(row.drop_events(build_context));
        }
        errors.finish()
    }

    fn drop_animations(
        &mut self,
        build_context: &mut crate::build::BuildContext,
    ) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.root.drop_animations(build_context));
        for row in &mut self.rows {
            errors.record(row.drop_animations(build_context));
        }
        errors.finish()
    }
}

fn selection(window_id: PlatformWindowId, element_id: ElementId) -> DevtoolsSelection {
    DevtoolsSelection {
        window_id,
        element_id,
        trace_ordinal: 0,
        widget: "Rect".into(),
        component_path: "Root.card".into(),
        source: DevtoolsSource {
            file: "src/view.rs".into(),
            line: 42,
            column: 9,
        },
        bounds: [0.0, 0.0, 100.0, 40.0],
        computed: DevtoolsComputedStyle::from_layout(
            &taffy::Layout {
                size: taffy::Size {
                    width: 100.0,
                    height: 40.0,
                },
                ..Default::default()
            },
            &taffy::Style::default(),
        ),
        style: DevtoolsStyleSnapshot::default(),
    }
}
