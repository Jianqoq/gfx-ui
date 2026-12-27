use std::{cell::Cell, rc::Rc};

use gfx_ui::{
    Color, MotionPolicy,
    build::{BuildContext, ElementSetup, SceneInfo, Widget},
    elements::{Empty, Rect},
    hit_test::result::BoxHitTestResult,
    interaction::spatial_index::ClipRegion,
    layout::StyleExt,
    macros::WidgetTrace,
    prelude::pct,
    rendering::backend::kurbo::Affine,
    var::StateCell,
};

pub use crate::devtools::widgets::dropdown_button::{DropdownButton, DropdownButtonModel};
use crate::devtools::widgets::dropdown_list::DropdownList;
use crate::devtools::widgets::dropdown_panel::{
    DropdownPanelAnchor, DropdownPanelOpenEvent, DropdownPanelRefs, DropdownPanelState,
    DropdownTriggerMode, after_panel_layout, apply_panel_styles, bind_panel_interaction_transform,
    hit_test_panel_portals, render_panel_drag_preview, render_panel_portals, shows_scroll_bar,
    wire_dropdown_trigger, wire_open_transition,
};
use crate::devtools::widgets::scroll_area::{
    ScrollArea, ScrollAreaStyle, ScrollAxes, ScrollBarPlacement,
};
use crate::devtools::widgets::scroll_bar::ScrollBarStyle;

pub struct DropdownStyleArgs {
    /// `None` fits the content; `Some(h)` caps the panel at a finite nonnegative height.
    pub max_height: Option<f32>,
    pub scroll_bar: ScrollBarStyle,
}

/// A dropdown that statically owns both its trigger and its frontmost panel.
///
/// The trigger remains in normal layout while the panel is rendered and hit-tested in the window
/// portal pass. Applications therefore own one `Dropdown<Trigger, Row>` child and do not need to
/// place a separate panel at a page or window root.
#[derive(WidgetTrace)]
pub struct Dropdown<Trigger: Widget = DropdownButton, Row: Widget = Empty> {
    #[widget_trace]
    pub trigger: Box<Trigger>,
    #[widget_trace]
    pub bg: Box<Rect>,
    #[widget_trace]
    list_area: Box<ScrollArea<DropdownList<Row>>>,

    panel: DropdownPanelState,
    pub show: StateCell<bool>,
    /// `Some` makes the panel use a window-coordinate point instead of trigger geometry.
    anchor_point: Rc<Cell<Option<(f32, f32)>>>,
}

impl<Trigger: Widget, Row: Widget> Dropdown<Trigger, Row> {
    /// Bind a reactive thumb color while retaining the configured hover visibility behavior.
    pub fn bind_scroll_bar_color(&mut self, color: &StateCell<Color>) -> &mut Self {
        self.list_area.bind_scroll_bar_color(color);
        self
    }

    pub fn list_mut(&mut self) -> &mut Rect {
        self.list_area.content.bg.as_mut()
    }

    pub fn items(&self) -> &[Box<Row>] {
        &self.list_area.content.items
    }

    pub fn items_mut(&mut self) -> &mut [Box<Row>] {
        &mut self.list_area.content.items
    }

    pub(crate) fn vertical_scroll_controller(&self) -> gfx_ui::elements::ScrollControllerY {
        self.list_area.vertical.controller()
    }

    pub(crate) fn panel_state(&self) -> DropdownPanelState {
        self.panel.clone()
    }

    pub(crate) fn panel_anchor(
        &self,
        pads: (f32, f32, f32, f32),
        show_below: bool,
    ) -> DropdownPanelAnchor {
        DropdownPanelAnchor {
            trigger: self.trigger.id(),
            panel: self.bg.id(),
            pads,
            show_below,
            point: self.anchor_point.clone(),
        }
    }
}

impl<Trigger: Widget, Row: Widget> Widget for Dropdown<Trigger, Row> {
    const HAS_PORTALS: bool = true;

    fn root(&self) -> &impl Widget {
        self.trigger.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.trigger.as_mut()
    }

    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        bind_panel_interaction_transform(
            self.trigger.as_mut(),
            self.bg.as_mut(),
            self.list_area.as_mut(),
            transform,
        );
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> gfx_ui::errors::Result<bool> {
        self.trigger.hit_test(result, pos, clip_region)
    }

    fn hit_test_portals(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> gfx_ui::errors::Result<bool> {
        hit_test_panel_portals(
            self.id(),
            self.trigger.as_ref(),
            self.bg.as_ref(),
            self.list_area.as_ref(),
            result,
            pos,
        )
    }

    fn contains_point(&self, pos: (f32, f32)) -> gfx_ui::errors::Result<bool> {
        self.trigger.contains_point(pos)
    }

    fn build(ctx: &mut BuildContext) -> gfx_ui::errors::Result<Box<Self>> {
        ctx.construct(|ctx| {
            let trigger = Trigger::build(ctx)?;
            let bg = Rect::build(ctx)?;
            let list_area = ScrollArea::<DropdownList<Row>>::build(ctx)?;
            let bg_x = StateCell::new(0.0);
            let bg_y = StateCell::new(0.0);
            let show = StateCell::new(false);
            let panel = DropdownPanelState::new(bg_x.clone(), bg_y.clone());
            ctx.tree.set_children(bg.id(), &[list_area.id()])?;
            ctx.add_child(trigger.id(), bg.id())?;
            ctx.register_portal_owner(trigger.id())?;
            Ok(Box::new(Self {
                trigger,
                bg,
                list_area,
                panel,
                show,
                anchor_point: Rc::new(Cell::new(None)),
            }))
        })
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> gfx_ui::errors::Result<bool> {
        let trigger_visible = self.trigger.before_compute_layout(ctx, parent_visible)?;
        let bg_visible = self.bg.before_compute_layout(ctx, trigger_visible)?;
        self.list_area.before_compute_layout(ctx, bg_visible)?;
        Ok(trigger_visible)
    }

    fn after_compute_layout(
        &mut self,
        ctx: &mut gfx_ui::app::SceneCtx,
    ) -> gfx_ui::errors::Result<SceneInfo> {
        after_panel_layout(
            self.trigger.as_mut(),
            self.bg.as_mut(),
            self.list_area.as_mut(),
            ctx,
        )
    }

    fn render(&mut self, ctx: &mut gfx_ui::core::RenderCtx<'_>) -> gfx_ui::build::Recording {
        ctx.render_widget(self.trigger.as_mut())
    }

    fn render_portals(
        &mut self,
        ctx: &mut gfx_ui::core::RenderCtx<'_>,
    ) -> gfx_ui::build::Recording {
        render_panel_portals(
            self.trigger.as_mut(),
            self.bg.as_mut(),
            self.list_area.as_mut(),
            ctx,
        )
    }

    fn render_drag_preview(
        &mut self,
        ctx: &mut gfx_ui::core::RenderCtx<'_>,
        source: gfx_ui::ids::ElementId,
    ) -> gfx_ui::build::Recording<bool> {
        render_panel_drag_preview(
            self.id(),
            self.trigger.as_mut(),
            self.bg.as_mut(),
            self.list_area.as_mut(),
            ctx,
            source,
        )
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.list_area.drop_widget(ctx));
        errors.record(self.bg.drop_widget(ctx));
        errors.record(self.trigger.drop_widget(ctx));
        errors.finish()
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.list_area.drop_events(ctx));
        errors.record(self.bg.drop_events(ctx));
        errors.record(self.trigger.drop_events(ctx));
        errors.finish()
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.list_area.drop_animations(ctx));
        errors.record(self.bg.drop_animations(ctx));
        errors.record(self.trigger.drop_animations(ctx));
        errors.finish()
    }
}

impl<Trigger: Widget + StyleExt, Row: Widget> StyleExt for Dropdown<Trigger, Row> {
    fn style_mut(&mut self) -> &mut gfx_ui::layout::Style {
        self.trigger.style_mut()
    }

    fn style(&self) -> &gfx_ui::layout::Style {
        self.trigger.style()
    }
}

/// Setup arguments for one statically materialized dropdown item.
pub type DropdownItemArgs<'a, Row> = (
    <Row as ElementSetup>::StyleArgs<'a>,
    <Row as ElementSetup>::ThemeArgs<'a>,
    <Row as ElementSetup>::ModelArgs<'a>,
    <Row as ElementSetup>::EventArgs<'a>,
);

pub struct DropdownEventArgs<'a, Row: Widget + ElementSetup> {
    pub item_args: Vec<DropdownItemArgs<'a, Row>>,
    /// Controls whether panel entry and exit are synchronous or animated.
    pub transition: MotionPolicy,
    /// Window-edge padding `(top, bottom, left, right)`. Top/bottom also define the trigger gap.
    pub pads: (f32, f32, f32, f32),
    /// `true` prefers the panel below the trigger; `false` prefers it above.
    pub show_below: bool,
}

impl<Trigger: Widget, Row: Widget + ElementSetup> Dropdown<Trigger, Row> {
    pub(crate) fn setup_events_with_mode(
        &mut self,
        ctx: &mut BuildContext,
        events: DropdownEventArgs<'_, Row>,
        mode: DropdownTriggerMode,
    ) -> gfx_ui::errors::Result<()> {
        let DropdownEventArgs {
            item_args,
            transition,
            pads,
            show_below,
        } = events;
        self.list_area.content.extend(ctx, |ctx| {
            let mut items = Vec::with_capacity(item_args.len());
            for args in item_args {
                let mut item = Row::build(ctx)?;
                item.setup(ctx, args.0, args.1, args.2, args.3)?;
                items.push(item);
            }
            Ok(items)
        })?;
        self.list_area.setup_events(ctx, ())?;

        let state = self.panel_state();
        let anchor = self.panel_anchor(pads, show_below);
        wire_dropdown_trigger(
            self.trigger.as_mut(),
            ctx,
            &self.show,
            anchor.clone(),
            &state,
            mode,
        );
        let list_id = self.list_area.content.id();
        wire_open_transition(
            self.bg.as_mut(),
            self.list_area.content.bg.as_mut(),
            ctx,
            state,
            DropdownPanelOpenEvent {
                anchor,
                list_id,
                transition,
                show: self.show.clone(),
                scroll_bar_motion: None,
            },
        )
    }
}

impl<Trigger: Widget, Row: Widget + ElementSetup> ElementSetup for Dropdown<Trigger, Row> {
    type StyleArgs<'a> = DropdownStyleArgs;
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = ();
    type EventArgs<'a> = DropdownEventArgs<'a, Row>;

    fn setup_styles(
        self: &mut Box<Self>,
        style: Self::StyleArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        let scroll_bar = style.scroll_bar.validate()?;
        self.panel.set_max_height(style.max_height)?;
        self.list_area.setup_styles(ScrollAreaStyle {
            axes: ScrollAxes::Vertical,
            placement: ScrollBarPlacement::Overlay,
            scroll_bar,
            ..ScrollAreaStyle::default()
        })?;
        self.list_area
            .vertical
            .visible(shows_scroll_bar(style.max_height));
        self.list_area
            .height(&self.panel.scroll_viewport_dimension)
            .content
            .width(pct(100.0))
            .flex_shrink(0.0);
        self.bg.opacity(&self.panel.progress);
        apply_panel_styles(
            &mut self.bg,
            &mut self.list_area.viewport,
            DropdownPanelRefs {
                bg_transform: &self.panel.transform,
                bg_h: self.panel.bg_h.as_state(),
                show: if self.panel.motion_installed.get() {
                    &self.panel.presented
                } else {
                    &self.show
                },
            },
        );
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        events: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.setup_events_with_mode(ctx, events, DropdownTriggerMode::Toggle)
    }
}

#[cfg(test)]
mod construction_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn rejected_style_preserves_measured_geometry_and_valid_caps_recompute_it() {
        use super::*;
        gfx_ui::testing::with_build_context(|ctx| {
            let mut dropdown = Dropdown::<Rect, DropdownButton>::build(ctx).unwrap();
            dropdown
                .setup_styles(DropdownStyleArgs {
                    max_height: Some(160.0),
                    scroll_bar: ScrollBarStyle::default(),
                })
                .unwrap();
            let geometry = dropdown.panel.prepare_geometry(240.0, 12.0).unwrap();
            dropdown.panel.commit_geometry(
                geometry,
                crate::devtools::widgets::dropdown_panel::PanelPosition {
                    translation: (10.0, 20.0),
                    placement: crate::devtools::widgets::popover::PopoverPlacement::BottomStart,
                },
            );
            dropdown.panel.progress.set(0.5);
            for (maximum, scrollbar) in [
                (Some(f32::NAN), ScrollBarStyle::default()),
                (
                    Some(80.0),
                    ScrollBarStyle {
                        hit_thickness: f32::NAN,
                        ..ScrollBarStyle::default()
                    },
                ),
            ] {
                assert!(
                    dropdown
                        .setup_styles(DropdownStyleArgs {
                            max_height: maximum,
                            scroll_bar: scrollbar,
                        })
                        .is_err()
                );
                assert_eq!(dropdown.panel.panel_height(), 160.0);
                assert_eq!(dropdown.panel.viewport_height(), 148.0);
                assert_eq!(
                    dropdown.panel.bg_h.get_val(),
                    gfx_ui::lib::taffy::Dimension::length(160.0)
                );
            }
            dropdown
                .setup_styles(DropdownStyleArgs {
                    max_height: Some(80.0),
                    scroll_bar: ScrollBarStyle::default(),
                })
                .unwrap();
            assert_eq!(dropdown.panel.panel_height(), 80.0);
            assert_eq!(dropdown.panel.viewport_height(), 68.0);
            assert_eq!(dropdown.panel.progress.get_val(), 0.5);
        });
    }

    #[test]
    fn motion_keeps_pixel_fitting_enabled_through_reversal_and_style_rebinding() {
        use super::*;
        gfx_ui::testing::with_build_context(|ctx| {
            let mut dropdown = Dropdown::<Rect, DropdownButton>::build(ctx).unwrap();
            for _ in 0..2 {
                dropdown
                    .setup_styles(DropdownStyleArgs {
                        max_height: None,
                        scroll_bar: ScrollBarStyle::default(),
                    })
                    .unwrap();
                for p in [0.0, 0.5, 1.0, 0.2] {
                    dropdown.panel.progress.set(p);
                    assert!(dropdown.bg.get_base().pixel_snap_scope_enabled());
                }
            }
        });
    }

    #[test]
    fn raw_dropdown_motion_transforms_the_scroll_view_and_rows_together() {
        use super::*;
        gfx_ui::testing::with_build_context(|ctx| {
            let mut dropdown = Dropdown::<Rect, DropdownButton>::build(ctx).unwrap();
            dropdown
                .setup_styles(DropdownStyleArgs {
                    max_height: None,
                    scroll_bar: ScrollBarStyle::default(),
                })
                .unwrap();
            dropdown
                .trigger
                .width(gfx_ui::prelude::px(120.0))
                .height(gfx_ui::prelude::px(24.0));
            dropdown.bg.visible(true).width(gfx_ui::prelude::px(120.0));
            let geometry = dropdown.panel.prepare_geometry(80.0, 0.0).unwrap();
            dropdown.panel.commit_geometry(
                geometry,
                crate::devtools::widgets::dropdown_panel::PanelPosition {
                    translation: (10.0, 30.0),
                    placement: crate::devtools::widgets::popover::PopoverPlacement::BottomStart,
                },
            );
            dropdown.panel.progress.set(0.5);
            gfx_ui::testing::semantic_snapshot(dropdown.as_mut(), ctx, (300.0, 220.0)).unwrap();
            let panel = dropdown.bg.get_base().world_transform();
            let viewport = dropdown.list_area.get_base().world_transform();
            assert_eq!(panel.as_coeffs()[..4], viewport.as_coeffs()[..4]);
            assert!((viewport.as_coeffs()[3] - 0.9).abs() < 0.001);
        });
    }

    use super::shows_scroll_bar;

    #[test]
    fn only_bounded_dropdowns_show_scrollbar_chrome() {
        // Every dropdown uses ScrollArea, but unbounded content has no reason to paint controls.
        assert!(!shows_scroll_bar(None));
        assert!(shows_scroll_bar(Some(240.0)));
    }
}
