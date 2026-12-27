use super::property_row::{DevtoolsNumericProperty, DevtoolsPropertyRow, DevtoolsPropertyRowArgs};
use gfx_ui::{
    build::{BuildContext, ElementSetup, SceneInfo, Widget},
    core::RenderCtx,
    devtools::{DEVTOOLS_STYLE_PROPERTIES, DevtoolsSession, DevtoolsStyleProperty},
    elements::Rect,
    hit_test::result::BoxHitTestResult,
    interaction::spatial_index::ClipRegion,
    layout::{Style, StyleExt},
    lib::peniko::kurbo::Affine,
    macros::WidgetTrace,
    prelude::{flex_column, pct, px},
    scene::scene_ctx::SceneCtx,
    var::StateCell,
};

/// Schema-backed stack for primitive-owned Style editors.
///
/// The list is intentionally a concrete widget rather than a fixed component hierarchy: adding a
/// property to the core schema creates and wires its editor without another inspector field.
#[derive(WidgetTrace)]
pub(super) struct DevtoolsStylePropertyList {
    #[widget_trace]
    root: Box<Rect>,
    #[widget_trace]
    // ElementSetup intentionally receives `&mut Box<Self>`; retaining each dynamic component in
    // its framework-owned box is required to run the normal setup lifecycle without type erasure.
    #[allow(clippy::vec_box)]
    rows: Vec<Box<DevtoolsPropertyRow>>,
}

impl StyleExt for DevtoolsStylePropertyList {
    fn style_mut(&mut self) -> &mut Style {
        self.root.style_mut()
    }

    fn style(&self) -> &Style {
        self.root.style()
    }
}

impl Widget for DevtoolsStylePropertyList {
    const HAS_PORTALS: bool = DevtoolsPropertyRow::HAS_PORTALS;

    fn root(&self) -> &impl Widget {
        self.root.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.root.as_mut()
    }

    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.root.bind_interaction_transform(transform);
        for row in &mut self.rows {
            row.bind_interaction_transform(transform);
        }
    }

    fn build(ctx: &mut BuildContext<'_>) -> gfx_ui::errors::Result<Box<Self>> {
        ctx.construct(|ctx| {
            let root = Rect::build(ctx)?;
            let mut rows = Vec::with_capacity(DEVTOOLS_STYLE_PROPERTIES.len());
            for _ in DEVTOOLS_STYLE_PROPERTIES {
                let row = DevtoolsPropertyRow::build(ctx)?;
                ctx.add_child(root.id(), row.id())?;
                rows.push(row);
            }
            Ok(Box::new(Self { root, rows }))
        })
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext<'_>,
        parent_visible: bool,
    ) -> gfx_ui::errors::Result<bool> {
        let root_visible = self.root.before_compute_layout(ctx, parent_visible)?;
        for row in &mut self.rows {
            row.before_compute_layout(ctx, root_visible)?;
        }
        Ok(parent_visible && self.is_visible())
    }

    fn after_compute_layout(
        &mut self,
        ctx: &mut SceneCtx<'_>,
    ) -> gfx_ui::errors::Result<SceneInfo> {
        let SceneInfo { x, y } = self
            .root
            .after_compute_layout(&mut ctx.child_ctx(ctx.parent_pos))?;
        for row in &mut self.rows {
            row.after_compute_layout(&mut ctx.child_ctx((x, y)))?;
        }
        Ok(SceneInfo { x, y })
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        ctx.render_widget(self.root.as_mut())?;
        for row in &mut self.rows {
            ctx.render_widget(row.as_mut())?;
        }
        std::ops::ControlFlow::Continue(())
    }

    fn render_portals(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        for row in &mut self.rows {
            ctx.render_widget_portals(row.as_mut())?;
        }
        std::ops::ControlFlow::Continue(())
    }

    fn render_drag_preview(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: gfx_ui::ids::ElementId,
    ) -> gfx_ui::build::Recording<bool> {
        if self.id() == source {
            self.render(ctx)?;
            self.render_portals(ctx)?;
            return std::ops::ControlFlow::Continue(true);
        }
        for row in &mut self.rows {
            if row.render_drag_preview(ctx, source)? {
                return std::ops::ControlFlow::Continue(true);
            }
        }
        std::ops::ControlFlow::Continue(false)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> gfx_ui::errors::Result<bool> {
        if result.ignores_subtree(self.id()) || !self.root.box_hit_test(pos)? {
            return Ok(false);
        }
        for row in self.rows.iter().rev() {
            if row.hit_test(result, pos, clip_region)? {
                return Ok(true);
            }
        }
        self.root.hit_test(result, pos, clip_region)
    }

    fn hit_test_portals(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> gfx_ui::errors::Result<bool> {
        if result.ignores_subtree(self.id()) || !self.root.is_visible() {
            return Ok(false);
        }
        for row in self.rows.iter().rev() {
            if row.hit_test_portals(result, pos)? {
                result.add(gfx_ui::hit_test::result::HitTestEntry {
                    target: self.root.id(),
                    position: pos,
                    cursor: self.root.get_base().get_cursor(),
                });
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn contains_point(&self, pos: (f32, f32)) -> gfx_ui::errors::Result<bool> {
        self.root.contains_point(pos)
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext<'_>) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for row in &mut self.rows {
            errors.record(row.drop_widget(ctx));
        }
        errors.record(self.root.drop_widget(ctx));
        errors.finish()
    }

    fn drop_events(&mut self, ctx: &mut BuildContext<'_>) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for row in &mut self.rows {
            errors.record(row.drop_events(ctx));
        }
        errors.record(self.root.drop_events(ctx));
        errors.finish()
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext<'_>) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for row in &mut self.rows {
            errors.record(row.drop_animations(ctx));
        }
        errors.record(self.root.drop_animations(ctx));
        errors.finish()
    }
}

impl ElementSetup for DevtoolsStylePropertyList {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = &'a DevtoolsSession;
    type EventArgs<'a> = &'a DevtoolsSession;

    fn setup_styles(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.root
            .width(pct(100.0))
            .flex_direction(flex_column())
            .gap(px(2.0));
        for row in &mut self.rows {
            row.setup_styles(())?;
        }
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, session: &DevtoolsSession) -> gfx_ui::errors::Result<()> {
        for (row, property) in self.rows.iter_mut().zip(DEVTOOLS_STYLE_PROPERTIES) {
            row.setup_model(style_property_args(session, property))?;
        }
        Ok(())
    }

    fn setup_theme(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        for row in &mut self.rows {
            row.setup_theme(())?;
        }
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext<'_>,
        session: &DevtoolsSession,
    ) -> gfx_ui::errors::Result<()> {
        for (row, property) in self.rows.iter_mut().zip(DEVTOOLS_STYLE_PROPERTIES) {
            row.setup_events(ctx, style_property_args(session, property))?;
        }
        Ok(())
    }
}

fn style_property_args(
    session: &DevtoolsSession,
    property: DevtoolsStyleProperty,
) -> DevtoolsPropertyRowArgs<'_> {
    DevtoolsPropertyRowArgs {
        session,
        property: DevtoolsNumericProperty::Style(property),
    }
}

#[cfg(test)]
impl DevtoolsStylePropertyList {
    pub(super) fn row_ids(&self) -> Vec<gfx_ui::ids::ElementId> {
        self.rows.iter().map(|row| row.id()).collect()
    }

    fn available_properties(&self) -> Vec<DevtoolsStyleProperty> {
        self.rows
            .iter()
            .zip(DEVTOOLS_STYLE_PROPERTIES)
            .filter_map(|(row, property)| row.is_available_for_test().then_some(property))
            .collect()
    }

    fn commit_for_test(
        &self,
        session: &DevtoolsSession,
        property: DevtoolsStyleProperty,
        text: &str,
    ) {
        let index = DEVTOOLS_STYLE_PROPERTIES
            .iter()
            .position(|candidate| *candidate == property)
            .expect("test property belongs to the style schema");
        self.rows[index].commit_for_test(session, DevtoolsNumericProperty::Style(property), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gfx_ui::{ids::ElementId, testing, testing::with_build_context};

    #[test]
    fn primitive_selection_filters_rows_and_input_commit_updates_the_session() {
        const RECT_VALUES: &[(DevtoolsStyleProperty, f32)] = &[
            (DevtoolsStyleProperty::RectOpacity, 0.8),
            (DevtoolsStyleProperty::RectRadiusTopLeft, 2.0),
            (DevtoolsStyleProperty::RectRadiusTopRight, 3.0),
            (DevtoolsStyleProperty::RectRadiusBottomRight, 4.0),
            (DevtoolsStyleProperty::RectRadiusBottomLeft, 5.0),
        ];
        const TEXT_VALUES: &[(DevtoolsStyleProperty, f32)] = &[
            (DevtoolsStyleProperty::TextFontSize, 12.0),
            (DevtoolsStyleProperty::TextLineHeight, 16.0),
            (DevtoolsStyleProperty::TextLetterSpacing, 0.0),
        ];

        with_build_context(|ctx| {
            let session = DevtoolsSession::new();
            session.select_element(testing::devtools_selection(
                ElementId::new(41),
                "Rect",
                RECT_VALUES,
            ));
            let mut list = DevtoolsStylePropertyList::build(ctx).unwrap();
            list.setup(ctx, (), (), &session, &session).unwrap();

            assert_eq!(
                list.available_properties(),
                RECT_VALUES
                    .iter()
                    .map(|(property, _)| *property)
                    .collect::<Vec<_>>()
            );
            list.commit_for_test(&session, DevtoolsStyleProperty::RectOpacity, "0.45");
            assert_eq!(
                session.style_value(DevtoolsStyleProperty::RectOpacity),
                Some(0.45)
            );

            session.select_element(testing::devtools_selection(
                ElementId::new(42),
                "Text",
                TEXT_VALUES,
            ));
            assert_eq!(
                list.available_properties(),
                TEXT_VALUES
                    .iter()
                    .map(|(property, _)| *property)
                    .collect::<Vec<_>>()
            );
        });
    }
}
