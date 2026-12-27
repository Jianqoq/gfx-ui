use gfx_ui::{
    Brush, Color,
    build::{BuildContext, Widget},
    elements::Rect,
    layout::StyleExt,
    prelude::{absolute, pct, px},
    props::{BorderRadius, BorderWidths},
    var::{DerivedCell, StateCell},
};

/// Shared keyboard focus-ring appearance for composite controls.
#[derive(Clone)]
pub struct FocusRingStyle {
    /// Border brush shown only for keyboard-visible focus.
    pub color: Brush,
    /// Inset border width in logical pixels.
    pub width: f32,
    /// Per-corner geometry, normally matched to the control's outer shape.
    pub border_radius: BorderRadius,
}

impl FocusRingStyle {
    /// Set the inset border width; the shared Rect boundary rejects invalid geometry.
    #[cfg(test)]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Set one radius for all four corners.
    pub fn radius(mut self, radius: f32) -> Self {
        self.border_radius = BorderRadius::all(radius);
        self
    }

    /// Set independent corner radii.
    #[cfg(test)]
    pub fn border_radius(mut self, border_radius: BorderRadius) -> Self {
        self.border_radius = border_radius;
        self
    }
}

impl Default for FocusRingStyle {
    fn default() -> Self {
        Self {
            color: Brush::Solid(Color::rgb(0, 120, 255)),
            width: 2.0,
            border_radius: BorderRadius::all(6.0),
        }
    }
}

pub(crate) fn apply_focus_ring_style(ring: &mut Rect, style: &FocusRingStyle) {
    // Preserve authored values for Rect's common geometry validation. Repairing them here hid
    // invalid configuration and made focus-ring behavior differ from every other Rect.
    ring.border_widths(BorderWidths::all(style.width))
        .border_radius(style.border_radius)
        .border_color(style.color.clone());
}

fn configure_focus_ring(ring: &mut Rect, style: &FocusRingStyle) {
    ring.position(absolute())
        .inset_left(px(0.0))
        .inset_top(px(0.0))
        .width(pct(100.0))
        .height(pct(100.0))
        .color(Color::TRANSPARENT);
    apply_focus_ring_style(ring, style);
}

pub(crate) fn wire_focus_ring<W: Widget>(
    ctx: &mut BuildContext,
    target: &mut W,
    visible: &StateCell<bool>,
) {
    let focused = visible.clone();
    target.on_focused(ctx, move |event_ctx| {
        focused.set_if_changed(event_ctx.event.is_focus_visible());
        Ok(())
    });
    let blurred = visible.clone();
    target.on_blurred(ctx, move |_| {
        blurred.set_if_changed(false);
        Ok(())
    });
}

/// Component-owned focus visibility and style binding for statically declared focus-ring rects.
///
/// Keeping this state in the component avoids adding focus-specific watches to every primitive
/// element. Effective visibility also follows control availability, so disabling a focused
/// control cannot leave a stale ring on screen.
pub(crate) struct FocusRingBinding {
    focus_visible: StateCell<bool>,
    effective_visible: DerivedCell<bool>,
    default_style: FocusRingStyle,
    style_override: Option<FocusRingStyle>,
}

impl Default for FocusRingBinding {
    fn default() -> Self {
        Self {
            focus_visible: StateCell::new(false),
            effective_visible: DerivedCell::new(false),
            default_style: FocusRingStyle::default(),
            style_override: None,
        }
    }
}

impl FocusRingBinding {
    pub(crate) fn set_style(&mut self, ring: &mut Rect, style: FocusRingStyle) {
        self.style_override = Some(style);
        self.apply_style(ring);
    }

    pub(crate) fn bind_enabled(&self, ring: &mut Rect, enabled: &StateCell<bool>) {
        self.bind_visibility(enabled);
        configure_focus_ring(ring, self.resolved_style());
        ring.visible(&self.effective_visible);
    }

    pub(crate) fn attach<W: Widget>(&self, ctx: &mut BuildContext, target: &mut W) {
        wire_focus_ring(ctx, target, &self.focus_visible);
    }

    fn apply_style(&self, ring: &mut Rect) {
        configure_focus_ring(ring, self.resolved_style());
        ring.visible(&self.effective_visible);
    }

    fn resolved_style(&self) -> &FocusRingStyle {
        self.style_override.as_ref().unwrap_or(&self.default_style)
    }

    fn bind_visibility(&self, enabled: &StateCell<bool>) {
        self.effective_visible.clear_bindings();
        let enabled_for_focus = enabled.clone();
        self.effective_visible
            .bind_cell(&self.focus_visible, move |focus_visible| {
                focus_visible && enabled_for_focus.get_val()
            });
        let focus_for_enabled = self.focus_visible.clone();
        self.effective_visible.bind_cell(enabled, move |enabled| {
            enabled && focus_for_enabled.get_val()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_focus_ring_geometry_reaches_the_shared_primitive_error_boundary() {
        gfx_ui::testing::with_build_context(|ctx| {
            let mut ring = Rect::build(ctx).unwrap();
            for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
                for style in [
                    FocusRingStyle::default().width(invalid),
                    FocusRingStyle::default().radius(invalid),
                ] {
                    configure_focus_ring(ring.as_mut(), &style);
                    assert!(
                        gfx_ui::testing::semantic_snapshot(ring.as_mut(), ctx, (40.0, 40.0))
                            .is_err()
                    );
                    configure_focus_ring(ring.as_mut(), &FocusRingStyle::default());
                    gfx_ui::testing::semantic_snapshot(ring.as_mut(), ctx, (40.0, 40.0)).unwrap();
                }
            }
        });
    }

    #[test]
    fn direct_and_independent_focus_style_fields_do_not_bypass_validation() {
        gfx_ui::testing::with_build_context(|ctx| {
            let mut ring = Rect::build(ctx).unwrap();
            for border_radius in [
                BorderRadius {
                    top_left: -1.0,
                    ..BorderRadius::all(3.0)
                },
                BorderRadius {
                    top_right: f32::NAN,
                    ..BorderRadius::all(3.0)
                },
                BorderRadius {
                    bottom_left: f32::INFINITY,
                    ..BorderRadius::all(3.0)
                },
                BorderRadius {
                    bottom_right: f32::NEG_INFINITY,
                    ..BorderRadius::all(3.0)
                },
            ] {
                let style = FocusRingStyle::default().border_radius(border_radius);
                configure_focus_ring(ring.as_mut(), &style);
                assert!(
                    gfx_ui::testing::semantic_snapshot(ring.as_mut(), ctx, (40.0, 40.0)).is_err()
                );
            }
            apply_focus_ring_style(
                ring.as_mut(),
                &FocusRingStyle {
                    width: -1.0,
                    ..FocusRingStyle::default()
                },
            );
            assert!(gfx_ui::testing::semantic_snapshot(ring.as_mut(), ctx, (40.0, 40.0)).is_err());
        });
    }

    #[test]
    fn disabled_controls_hide_and_restore_their_keyboard_focus_ring() {
        let binding = FocusRingBinding::default();
        let enabled = StateCell::new(true);
        binding.bind_visibility(&enabled);

        binding.focus_visible.set(true);
        assert!(binding.effective_visible.get_val());
        enabled.set(false);
        assert!(!binding.effective_visible.get_val());
        enabled.set(true);
        assert!(binding.effective_visible.get_val());
        binding.focus_visible.set(false);
        assert!(!binding.effective_visible.get_val());
    }
}
