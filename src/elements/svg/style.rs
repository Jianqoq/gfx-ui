use crate::{build::BuildContext, ids::ElementId, interaction::PointerEvents};
use rustc_hash::FxHashMap;
use taffy::{Dimension, GridPlacement, Line};

/// Native SVG defaults supplied by a containing surface. Layout and pointer declarations
/// apply only to a direct native child. Current color follows text color throughout the scope.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SvgDescendantStyle {
    /// Override the authored logical width and height while directly attached to the owner.
    pub direct_size: Option<[f32; 2]>,
    /// Default hit policy for a direct child. An explicit SVG policy takes precedence.
    pub direct_pointer_events: Option<PointerEvents>,
    /// Use the nearest native text color for SVGs without an explicit current-color declaration.
    pub inherit_current_color: bool,
}

/// Fallback declarations for all native SVG descendants. The nearest nonempty field wins;
/// explicit SVG declarations and direct-child rules keep priority.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SvgDescendantDefaults {
    pub size: Option<[f32; 2]>,
    pub flex_shrink: Option<f32>,
    pub pointer_events: Option<PointerEvents>,
}

impl SvgDescendantDefaults {
    fn inherit(&mut self, outer: Self) {
        self.size = self.size.or(outer.size);
        self.flex_shrink = self.flex_shrink.or(outer.flex_shrink);
        self.pointer_events = self.pointer_events.or(outer.pointer_events);
    }

    pub(super) fn project(self, layout: &mut taffy::Style, explicit_shrink: bool) {
        project_fallback_size(layout, self.size);
        if !explicit_shrink && let Some(shrink) = self.flex_shrink {
            layout.flex_shrink = shrink;
        }
    }

    pub(super) fn layout_changed(self, old: Self) -> bool {
        self.size != old.size || self.flex_shrink != old.flex_shrink
    }
}

/// Placement supplied by a containing surface for its direct SVG children.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SvgChildPlacement {
    /// Used for an automatic dimension. Explicit widget sizing and a forced SVG size take precedence.
    pub fallback_size: Option<[f32; 2]>,
    /// Used when the SVG has no authored grid row.
    pub grid_row_span: Option<u16>,
    /// Physical x/y offset in the parent's local coordinates, applied after layout.
    pub paint_offset: [f32; 2],
}

impl SvgChildPlacement {
    pub(super) fn layout_changed(self, old: Self) -> bool {
        self.fallback_size != old.fallback_size || self.grid_row_span != old.grid_row_span
    }

    pub(super) fn project(self, layout: &mut taffy::Style) {
        project_fallback_size(layout, self.fallback_size);
        if let Some(span) = self.grid_row_span
            && layout.grid_row.start == GridPlacement::Auto
            && layout.grid_row.end == GridPlacement::Auto
        {
            layout.grid_row = Line {
                start: GridPlacement::Span(span),
                end: GridPlacement::Span(span),
            };
        }
    }
}

pub(super) fn project_fallback_size(layout: &mut taffy::Style, size: Option<[f32; 2]>) {
    if let Some([width, height]) = size {
        if layout.size.width == Dimension::auto() {
            layout.size.width = Dimension::length(width);
        }
        if layout.size.height == Dimension::auto() {
            layout.size.height = Dimension::length(height);
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Declarations {
    style: SvgDescendantStyle,
    placement: SvgChildPlacement,
    descendants: SvgDescendantDefaults,
    layout_pixel_grid: Option<bool>,
    hide_direct_children: bool,
}

fn validate_size(size: Option<[f32; 2]>) -> anyhow::Result<()> {
    if let Some(size) = size {
        anyhow::ensure!(
            size.into_iter()
                .all(|value| value.is_finite() && value >= 0.0),
            "SVG child sizes must be finite and nonnegative",
        );
    }
    Ok(())
}

impl BuildContext<'_> {
    /// Choose layout-pixel alignment for descendant SVG viewport origins. `Some(false)`
    /// restores device-pixel alignment within this owner, and `None` resumes inheritance.
    /// The SVG's own pixel-fitting gates, source viewBox and stroke geometry still apply.
    pub fn provide_svg_descendant_layout_pixel_grid(
        &mut self,
        owner: ElementId,
        enabled: Option<bool>,
    ) -> anyhow::Result<()> {
        self.update_svg_declarations(owner, |entry| entry.layout_pixel_grid = enabled)
    }

    /// Supply fallback dimensions to all native SVG descendants. The nearest owner wins;
    /// explicit widget dimensions and direct-child placement/forced sizing take precedence.
    /// None withdraws this owner's default. Stable frames reuse the resolved ancestry.
    pub fn provide_svg_descendant_size(
        &mut self,
        owner: ElementId,
        size: Option<[f32; 2]>,
    ) -> anyhow::Result<()> {
        validate_size(size)?;
        self.update_svg_declarations(owner, |entry| entry.descendants.size = size)
    }

    /// Replace fallback declarations for all SVG descendants. Empty fields inherit from the
    /// next containing provider. Invalid input rejects replacement atomically.
    pub fn provide_svg_descendant_defaults(
        &mut self,
        owner: ElementId,
        defaults: SvgDescendantDefaults,
    ) -> anyhow::Result<()> {
        validate_size(defaults.size)?;
        if let Some(shrink) = defaults.flex_shrink {
            anyhow::ensure!(
                shrink.is_finite() && shrink >= 0.0,
                "SVG flex shrink must be finite and nonnegative"
            );
        }
        self.update_svg_declarations(owner, |entry| entry.descendants = defaults)
    }

    /// Replace the owner's SVG defaults. The declarations are retired when the owner is removed.
    pub fn provide_svg_descendant_style(
        &mut self,
        owner: ElementId,
        style: SvgDescendantStyle,
    ) -> anyhow::Result<()> {
        validate_size(style.direct_size)?;
        self.update_svg_declarations(owner, |entry| entry.style = style)
    }

    /// Apply display:none to the owner's direct SVG children. Clearing this rule
    /// restores each child's own display declaration and preserves its identity.
    pub fn provide_svg_direct_children_hidden(
        &mut self,
        owner: ElementId,
        hidden: bool,
    ) -> anyhow::Result<()> {
        self.update_svg_declarations(owner, |entry| entry.hide_direct_children = hidden)
    }

    /// Replace fallback layout and painted placement for the owner's direct SVG children.
    pub fn provide_svg_child_placement(
        &mut self,
        owner: ElementId,
        placement: SvgChildPlacement,
    ) -> anyhow::Result<()> {
        validate_size(placement.fallback_size)?;
        anyhow::ensure!(
            placement.grid_row_span != Some(0),
            "SVG child row span must be positive"
        );
        anyhow::ensure!(
            placement.paint_offset.into_iter().all(f32::is_finite),
            "SVG child paint offset must be finite"
        );
        self.update_svg_declarations(owner, |entry| entry.placement = placement)
    }

    fn update_svg_declarations(
        &mut self,
        owner: ElementId,
        apply: impl FnOnce(&mut Declarations),
    ) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        let old = self.scene.svg_styles.entries.get(&owner).copied();
        let mut entry = old.unwrap_or_default();
        apply(&mut entry);
        if old.unwrap_or_default() == entry {
            return Ok(());
        }
        if old.is_none() {
            self.on_unmount(owner, move |ctx| {
                ctx.scene.svg_styles.entries.remove(&owner);
                ctx.scene.svg_styles.advance();
                ctx.redraw_signal.set(true);
                Ok(())
            })?;
        }
        self.scene.svg_styles.entries.insert(owner, entry);
        self.scene.svg_styles.advance();
        self.redraw_signal.set(true);
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct SvgStyleRegistry {
    entries: FxHashMap<ElementId, Declarations>,
    revision: u64,
}

impl SvgStyleRegistry {
    fn advance(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

#[derive(Default)]
pub(super) struct Scope {
    observed: (u64, u64),
    pub(super) style: SvgDescendantStyle,
    pub(super) placement: SvgChildPlacement,
    pub(super) descendants: SvgDescendantDefaults,
    pub(super) layout_pixel_grid: bool,
    pub(super) hidden: bool,
}

impl Scope {
    pub(super) fn prepare(&mut self, ctx: &BuildContext, id: ElementId) -> anyhow::Result<()> {
        let rules = &ctx.scene.svg_styles;
        let observed = (rules.revision, ctx.tree.structure_generation());
        if self.observed == observed {
            return Ok(());
        }
        let mut declarations = Declarations::default();
        let mut descendants = SvgDescendantDefaults::default();
        let mut layout_pixel_grid = None;
        if !rules.entries.is_empty() {
            for (depth, ancestor) in ctx.tree.node(id)?.ancestors().skip(1).enumerate() {
                if let Some(rule) = rules.entries.get(&ancestor.id()) {
                    if depth == 0 {
                        declarations.style = rule.style;
                        declarations.placement = rule.placement;
                        declarations.hide_direct_children = rule.hide_direct_children;
                    }
                    declarations.style.inherit_current_color |= rule.style.inherit_current_color;
                    descendants.inherit(rule.descendants);
                    layout_pixel_grid = layout_pixel_grid.or(rule.layout_pixel_grid);
                }
            }
        }
        self.style = declarations.style;
        self.placement = declarations.placement;
        self.descendants = descendants;
        self.layout_pixel_grid = layout_pixel_grid.unwrap_or_default();
        self.hidden = declarations.hide_direct_children;
        self.observed = observed;
        Ok(())
    }
}
