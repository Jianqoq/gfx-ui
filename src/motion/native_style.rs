//! Native property overrides are a presentation layer over authored reactive styles.
use super::{Property, Visual};
use crate::{
    build::{BuildContext, Widget},
    layout::{StyleExt, layout_style::Style},
};
use std::collections::BTreeMap;
#[derive(Clone, Default)]
struct Layer {
    visual: Visual,
    auto: [bool; 2],
}
#[derive(Clone, Default)]
pub(crate) struct NativeStyles(BTreeMap<u32, Layer>);
impl NativeStyles {
    fn dimension(&self, property: Property) -> Option<taffy::Dimension> {
        let index = usize::from(property == Property::Height);
        self.0.values().find_map(|layer| {
            if layer.auto[index] {
                Some(taffy::Dimension::auto())
            } else {
                layer
                    .visual
                    .0
                    .get(&property)
                    .map(|value| taffy::Dimension::length((*value as f32).max(0.0)))
            }
        })
    }
    fn get(&self, property: Property) -> Option<f32> {
        if matches!(property, Property::Width | Property::Height) {
            let value = self.dimension(property)?.into_raw();
            return value.is_length_or_percentage().then(|| value.value());
        }
        self.0
            .values()
            .find_map(|layer| layer.visual.0.get(&property).copied())
            .map(|value| value as f32)
    }
    fn visual(&self) -> Visual {
        let mut result = Visual::default();
        for layer in self.0.values().rev() {
            result.0.extend(&layer.visual.0);
        }
        result
    }
}
impl Style {
    pub(crate) fn motion_number(&self, property: Property) -> Option<f32> {
        self.motion
            .as_deref()
            .and_then(|motion| motion.get(property))
    }
    pub(crate) fn motion_dimension(&self, property: Property) -> Option<taffy::Dimension> {
        self.motion
            .as_deref()
            .and_then(|motion| motion.dimension(property))
    }
    fn prune_motion(&mut self, slot: u32) {
        if let Some(motion) = &mut self.motion {
            if motion.0.get(&slot).is_some_and(|layer| {
                layer.visual.0.is_empty() && !layer.auto.into_iter().any(|auto| auto)
            }) {
                motion.0.remove(&slot);
            }
            if motion.0.is_empty() {
                self.motion = None;
            }
        }
    }
    pub(crate) fn set_motion(&mut self, slot: u32, mut visual: Visual) -> bool {
        // This is the native output boundary. Preserve f64 in the engine, but compare native
        // f32 values here so sub-f32 progress cannot serialize unchanged Taffy/paint repeatedly.
        for value in visual.0.values_mut() {
            *value = f64::from(*value as f32);
        }
        let layout = |visual: &Visual| {
            Visual(
                visual
                    .0
                    .iter()
                    .filter(|(property, _)| property.affects_layout())
                    .map(|(property, value)| (*property, *value))
                    .collect(),
            )
        };
        let previous = self
            .motion
            .as_deref()
            .and_then(|motion| motion.0.get(&slot));
        let changed =
            previous.map_or_else(Visual::default, |layer| layout(&layer.visual)) != layout(&visual);
        if previous.is_some_and(|layer| layer.visual == visual) {
            return false;
        }
        if visual.0.is_empty() && previous.is_none() {
            return false;
        }
        self.motion
            .get_or_insert_with(Default::default)
            .0
            .entry(slot)
            .or_default()
            .visual = visual;
        self.prune_motion(slot);
        changed
    }
    pub(crate) fn set_motion_auto(&mut self, slot: u32, auto: [bool; 2]) -> bool {
        let previous = self
            .motion
            .as_deref()
            .and_then(|motion| motion.0.get(&slot))
            .map_or([false; 2], |layer| layer.auto);
        if previous == auto {
            return false;
        }
        self.motion
            .get_or_insert_with(Default::default)
            .0
            .entry(slot)
            .or_default()
            .auto = auto;
        self.prune_motion(slot);
        true
    }
    pub(crate) fn motion_paint(&self) -> Visual {
        let mut visual = self
            .motion
            .as_deref()
            .map_or_else(Visual::default, NativeStyles::visual);
        visual.0.retain(|property, _| !property.affects_layout());
        visual
    }
}
pub(super) fn base<W: Widget + StyleExt>(
    view: &W,
    ctx: &BuildContext<'_>,
) -> anyhow::Result<Visual> {
    use taffy::CompactLength;
    let style = view.style();
    let layout = ctx.tree.layout(view.id())?;
    let parent = ctx
        .tree
        .node(view.id())?
        .ancestors()
        .nth(1)
        .map(|node| node.id());
    let basis = parent
        .map(|owner| ctx.tree.layout(owner))
        .transpose()?
        .map(content_size)
        .unwrap_or_default();
    let own_content = content_size(layout);
    let size = css_size(ctx.tree, view.id())?;
    let resolve = |raw: CompactLength, axis: f32, fallback: f32| match raw.tag() {
        CompactLength::LENGTH_TAG => raw.value(),
        CompactLength::PERCENT_TAG => raw.value() * axis,
        _ => fallback,
    };
    let mut visual = view.motion_base_values();
    for (property, raw, axis, fallback) in [
        (
            Property::Width,
            style.preferred_width().into_raw(),
            basis.width,
            size[0] as f32,
        ),
        (
            Property::Height,
            style.height.get().into_raw(),
            basis.height,
            size[1] as f32,
        ),
    ] {
        // A measured auto size is an authored source only when no Motion override owns it.
        // Otherwise this is the previous animation output, which must never become its base.
        if raw.is_length_or_percentage() || style.motion_number(property).is_none() {
            visual
                .0
                .insert(property, f64::from(resolve(raw, axis, fallback)));
        }
    }
    for (property, raw) in [
        (Property::PaddingLeft, style.padding_left.get().into_raw()),
        (Property::PaddingRight, style.padding_right.get().into_raw()),
        (Property::PaddingTop, style.padding_top.get().into_raw()),
        (
            Property::PaddingBottom,
            style.padding_bottom.get().into_raw(),
        ),
        (Property::MarginLeft, style.margin_left.get().into_raw()),
        (Property::MarginRight, style.margin_right.get().into_raw()),
        (Property::MarginTop, style.margin_top.get().into_raw()),
        (Property::MarginBottom, style.margin_bottom.get().into_raw()),
    ] {
        visual
            .0
            .insert(property, f64::from(resolve(raw, basis.width, 0.0)));
    }
    // Percentage gaps resolve against this container's content axis, unlike spacing/margins.
    for (property, raw, axis) in [
        (
            Property::GapX,
            style.gap_width.get().into_raw(),
            own_content.width,
        ),
        (
            Property::GapY,
            style.gap_height.get().into_raw(),
            own_content.height,
        ),
    ] {
        visual
            .0
            .insert(property, f64::from(resolve(raw, axis, 0.0)));
    }
    super::controller::validate_visual(&visual)?;
    Ok(visual)
}

fn content_size(layout: &taffy::Layout) -> taffy::Size<f32> {
    taffy::Size {
        width: (layout.size.width
            - layout.padding.left
            - layout.padding.right
            - layout.border.left
            - layout.border.right)
            .max(0.0),
        height: (layout.size.height
            - layout.padding.top
            - layout.padding.bottom
            - layout.border.top
            - layout.border.bottom)
            .max(0.0),
    }
}
pub(super) fn css_size(
    tree: &crate::layout::LayoutTree,
    owner: crate::ids::ElementId,
) -> anyhow::Result<[f64; 2]> {
    let node = tree.node(owner)?;
    let layout = node.layout();
    let size = if node.style().box_sizing == taffy::BoxSizing::ContentBox {
        content_size(layout)
    } else {
        layout.size
    };
    Ok([f64::from(size.width), f64::from(size.height)])
}
