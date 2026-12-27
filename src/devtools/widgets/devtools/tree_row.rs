use std::time::Duration;

use crate::devtools::widgets::{
    icons::chevron::{ChevronDirection, chevron_draws},
    item_feedback::{ItemFeedback, ItemFeedbackTransitions, ItemState, ItemVisualState},
    virtual_tree_view::TreeRowMeta,
};
use gfx_ui::{
    Brush, Color, MotionPolicy,
    build::{BuildContext, ElementSetup, Widget},
    elements::{Empty, Icon, IconDrawList, Rect, Text},
    layout::StyleExt,
    macros::component,
    prelude::{align_center, flex_row, pct, px},
    props::BorderRadius,
    rendering::backend::kurbo::Rect as KurboRect,
    text::{TextAlign, TextWeight},
    var::CheckedDerived,
};

use super::theme::{
    ACCENT, HOVER_SURFACE, SELECTED_SURFACE, TEXT, TEXT_DIM, TEXT_MUTED, TYPE_SURFACE, TYPE_TEXT,
    UI_FONT,
};
use super::tree::DevtoolsTreeItem;

pub(super) const TREE_INDENT: f32 = 18.0;

#[component(hierarchy: root { rail disclosure { chevron } label type_badge { type_label } spacer status },
    initialize: initialize_checked,
)]
pub(super) struct DevtoolsTreeRow {
    #[child]
    root: Rect,
    #[child]
    rail: Rect,
    #[child]
    disclosure: Rect,
    #[child]
    chevron: Icon,
    #[child]
    label: Text,
    #[child]
    type_badge: Rect,
    #[child]
    type_label: Text,
    #[child]
    spacer: Empty,
    #[child]
    status: Text,

    #[default(None)]
    feedback: Option<ItemFeedback>,
    #[default(CheckedDerived::new(Brush::Solid(Color::TRANSPARENT), build_ctx.error_reporter()))]
    background: CheckedDerived<Brush>,
}

impl ElementSetup for DevtoolsTreeRow {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = ();
    type EventArgs<'a> = ();

    fn setup_styles(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.root
            .width(pct(100.0))
            .flex_direction(flex_row())
            .align_items(align_center())
            .pad_right(px(12.0))
            .color(self.background.as_state());
        self.rail.width(px(2.0)).height(pct(100.0)).flex_shrink(0.0);
        self.disclosure
            .width(px(20.0))
            .height(px(20.0))
            .flex_shrink(0.0)
            .align_items(align_center())
            .border_radius(BorderRadius::all(4.0));
        self.chevron
            .width(px(12.0))
            .height(px(12.0))
            .view_box(KurboRect::new(0.0, 0.0, 16.0, 16.0));
        self.label
            .min_width(px(0.0))
            .flex_shrink(1.0)
            .font_size(12.0)
            .line_height(18.0)
            .family(super::theme::CODE_FONT)
            .align(TextAlign::Left);
        self.type_badge
            .height(px(20.0))
            .flex_shrink(0.0)
            .align_items(align_center())
            .pad_left(px(6.0))
            .pad_right(px(6.0))
            .border_radius(BorderRadius::all(4.0))
            .color(TYPE_SURFACE);
        self.type_label
            .font_size(11.0)
            .line_height(16.0)
            .family(super::theme::CODE_FONT)
            .weight(TextWeight::MEDIUM)
            .align(TextAlign::Left)
            .color(TYPE_TEXT);
        self.spacer.width(px(0.0)).flex_grow(1.0);
        self.status
            .flex_shrink(0.0)
            .font_size(11.0)
            .line_height(18.0)
            .family(UI_FONT)
            .weight(TextWeight::MEDIUM)
            .align(TextAlign::Right);
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        _: (),
    ) -> gfx_ui::errors::Result<()> {
        let feedback = ItemFeedback::install(
            ctx,
            self.root.as_mut(),
            ItemState::default(),
            ItemFeedbackTransitions {
                highlight: Some(MotionPolicy::Animated(Duration::from_millis(120))),
                press: None,
            },
        );
        bind_background(&self.background, feedback.visual());
        self.feedback = Some(feedback);
        Ok(())
    }
}

impl DevtoolsTreeRow {
    fn initialize_checked(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let background = self.background.clone();
        // Reactive computation ownership ends with the node, even if the widget box is retained.
        ctx.on_unmount(self.id(), move |_| {
            background.clear_bindings();
            Ok(())
        })?;
        Ok(())
    }

    pub(super) fn bind(
        &mut self,
        node_id: &str,
        item: &DevtoolsTreeItem,
        meta: &TreeRowMeta,
        selected: bool,
        hovered: bool,
    ) {
        let item_name = if item.label.is_empty() {
            item.widget_type.clone()
        } else {
            format!("{}, {}", item.label, item.widget_type)
        };
        let accessible_name = if item.hidden {
            format!("{item_name}, hidden")
        } else {
            item_name
        };
        self.root
            .automation_id(format!("devtools-tree-{node_id}"))
            .accessible_name(accessible_name);
        let feedback = self
            .feedback
            .as_ref()
            .expect("DevtoolsTreeRow must be set up before it is bound");
        let state = ItemState {
            highlighted: hovered,
            selected,
            enabled: true,
        };
        if feedback.state() != state {
            feedback.rebind(state);
        }
        self.rail
            .color(if selected { ACCENT } else { Color::TRANSPARENT });
        self.disclosure
            .margin_left(px(TREE_INDENT * meta.depth as f32))
            .color(Color::TRANSPARENT);
        self.chevron.draws(if meta.has_children {
            chevron_draws(
                if item.hidden {
                    TEXT_DIM
                } else if selected {
                    ACCENT
                } else {
                    TEXT_MUTED
                },
                if meta.expanded {
                    ChevronDirection::Down
                } else {
                    ChevronDirection::Right
                },
            )
        } else {
            IconDrawList::default()
        });
        self.label
            .text(item.label.clone())
            .visible(!item.label.is_empty())
            .weight(if meta.has_children {
                TextWeight::MEDIUM
            } else {
                TextWeight::NORMAL
            })
            .color(if item.hidden {
                TEXT_DIM
            } else if selected {
                ACCENT
            } else {
                TEXT
            });
        self.type_badge
            .margin_left(px(if item.label.is_empty() { 0.0 } else { 6.0 }))
            .color(if item.hidden {
                super::theme::SECTION_SURFACE
            } else {
                TYPE_SURFACE
            });
        self.type_label
            .text(item.widget_type.clone())
            .color(if item.hidden { TEXT_DIM } else { TYPE_TEXT });
        self.status
            .text(if item.hidden { "hidden" } else { "" }.to_owned())
            .color(TEXT_DIM)
            .visible(item.hidden);
    }
}

fn bind_background(
    output: &CheckedDerived<Brush>,
    visual: &gfx_ui::var::DerivedCell<ItemVisualState>,
) {
    let visual = visual.clone();
    output.bind_eq([visual.dependency()], move || {
        let visual = visual.get_val();
        let color = if visual.selected {
            Ok(SELECTED_SURFACE)
        } else {
            Color::TRANSPARENT.interpolate(HOVER_SURFACE, visual.highlight_progress)
        }?;
        Ok::<_, gfx_ui::ColorInterpolationError>(Brush::Solid(color))
    });
}

#[cfg(test)]
mod lifecycle_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use gfx_ui::testing::with_build_context;

    #[test]
    fn row_installs_animated_pointer_hover_feedback() {
        with_build_context(|ctx| {
            let mut row = DevtoolsTreeRow::build(ctx).unwrap();
            row.setup(ctx, (), (), (), ()).unwrap();

            // Regression: virtual Devtools rows previously bound only static colors, so pointer
            // entry registered no animation and produced no gradual hover feedback.
            assert_eq!(
                ctx.motion_manager.get_component_animations(&row.id()).len(),
                1
            );
        });
    }

    #[test]
    fn widget_type_is_nested_inside_its_badge_rect() {
        with_build_context(|ctx| {
            let row = DevtoolsTreeRow::build(ctx).unwrap();

            assert_eq!(
                ctx.tree.parent(row.type_label.id()).unwrap(),
                Some(row.type_badge.id())
            );
        });
    }
}
