use std::{
    cell::{Cell, RefCell},
    ops::Deref,
    rc::Rc,
};

use super::{
    ScrollAxis,
    geometry::{ScrollBarGeometry, calculate as calculate_geometry},
    press::PressMotion,
};
use crate::var::StateCell;

#[derive(Clone, Copy, Default)]
pub(super) struct DragState {
    pub start_cursor: f32,
    pub start_offset: f64,
}

#[derive(Clone, Copy)]
pub(super) struct SpringState {
    pub elasticity: f32,
    pub spring_offset: f32,
    pub overscroll: f64,
}

impl SpringState {
    pub fn new(elasticity: f32) -> Self {
        Self {
            elasticity,
            spring_offset: 0.0,
            overscroll: 0.0,
        }
    }

    /// Evaluate a displacement against a positive validated viewport.
    pub fn set_overscroll(&mut self, overscroll: f64, viewport: f32) {
        self.overscroll = overscroll;
        let viewport = f64::from(viewport);
        let elasticity = f64::from(self.elasticity);
        self.spring_offset = (overscroll.abs() * viewport * elasticity
            / (viewport + elasticity * overscroll.abs())
            * overscroll.signum()) as f32;
    }

    pub fn drag_start_offset(self, logical_offset: f32) -> f64 {
        // Keep the actual drag displacement. Inverting a rounded spring sample can divide by
        // zero at its asymptote and cannot reconstruct the original value in either direction.
        f64::from(logical_offset) + self.overscroll
    }
}

#[derive(Clone)]
pub(super) struct ScrollBarState(Rc<ScrollBarInner>);

pub(super) struct ScrollBarInner {
    pub logical_offset: StateCell<f32>,
    pub drag_state: StateCell<DragState>,
    pub viewport_size: StateCell<(f32, f32)>,
    pub rail_size: StateCell<Option<(f32, f32)>>,
    pub content_size: StateCell<(f32, f32)>,
    pub min_thumb: StateCell<f32>,
    pub round_thumb_length: StateCell<bool>,
    pub interaction_thickness: StateCell<f32>,
    /// `None` derives the wheel multiplier from the live viewport extent.
    pub sensitivity: StateCell<Option<f32>>,
    pub line_step: StateCell<f32>,
    pub page_step: StateCell<Option<f32>>,
    pub show_endpoints: StateCell<bool>,
    pub endpoint_extent: StateCell<f32>,
    pub endpoint_gap: StateCell<f32>,
    pub arrow_extent: StateCell<f32>,
    pub active: StateCell<bool>,
    pub thumb_axis_range: StateCell<(f32, f32)>,
    pub spring: StateCell<Option<SpringState>>,
    pub redraw_signal: Rc<Cell<bool>>,
    pub press_motion: RefCell<Option<Rc<PressMotion>>>,
    measured: Cell<u8>,
    motion_readiness: RefCell<Option<StateCell<()>>>,
}

impl Deref for ScrollBarState {
    type Target = ScrollBarInner;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl ScrollBarState {
    pub fn new(redraw_signal: Rc<Cell<bool>>) -> Self {
        Self(Rc::new(ScrollBarInner {
            logical_offset: StateCell::new(0.0),
            drag_state: StateCell::new(DragState::default()),
            viewport_size: StateCell::new((0.0, 0.0)),
            rail_size: StateCell::new(None),
            content_size: StateCell::new((0.0, 0.0)),
            min_thumb: StateCell::new(20.0),
            round_thumb_length: StateCell::new(false),
            interaction_thickness: StateCell::new(6.0),
            sensitivity: StateCell::new(None),
            line_step: StateCell::new(40.0),
            page_step: StateCell::new(None),
            show_endpoints: StateCell::new(false),
            endpoint_extent: StateCell::new(16.0),
            endpoint_gap: StateCell::new(0.0),
            arrow_extent: StateCell::new(7.0),
            active: StateCell::new(false),
            thumb_axis_range: StateCell::new((0.0, 0.0)),
            spring: StateCell::new(None),
            redraw_signal,
            press_motion: RefCell::new(None),
            measured: Cell::new(0),
            motion_readiness: RefCell::default(),
        }))
    }

    pub fn cancel_press(&self) {
        if let Some(press) = self.press_motion.borrow().as_ref() {
            press.cancel();
        }
    }

    pub fn mark_measured(&self, viewport: bool, content: bool) {
        let measured = self.measured.get() | u8::from(viewport) | (u8::from(content) << 1);
        if self.measured.replace(measured) != measured {
            let signal = self.motion_readiness.borrow().clone();
            if let Some(signal) = signal {
                signal.set(());
            }
        }
    }

    pub fn metrics_ready(&self) -> bool {
        self.measured.get() == 3
    }

    pub fn motion_readiness(&self) -> StateCell<()> {
        self.motion_readiness
            .borrow_mut()
            .get_or_insert_with(|| StateCell::new(()))
            .clone()
    }

    pub fn visual_offset(&self) -> f32 {
        let spring_offset = self
            .spring
            .get_val()
            .map_or(0.0, |spring| spring.spring_offset);
        (f64::from(self.logical_offset.get_val()) + f64::from(spring_offset)).floor() as f32
    }

    pub fn max_offset<D: ScrollAxis>(&self) -> f32 {
        let content_size = self.content_size.get_val();
        let viewport_size = self.viewport_size.get_val();
        (D::viewport(content_size) - D::viewport(viewport_size)).max(0.0)
    }

    pub fn clamp_offset<D: ScrollAxis>(&self) {
        self.logical_offset
            .set_if_changed(self.logical_offset.get_val().min(self.max_offset::<D>()));
    }

    pub fn validate_parameters(&self) -> anyhow::Result<()> {
        use crate::elements::geometry::{finite, non_negative};
        for (value, property) in [
            (self.min_thumb.get_val(), "ScrollBar.min_thumb"),
            (
                self.interaction_thickness.get_val(),
                "ScrollBar.interaction_thickness",
            ),
            (self.line_step.get_val(), "ScrollBar.line_step"),
            (self.endpoint_extent.get_val(), "ScrollBar.endpoint_extent"),
            (self.endpoint_gap.get_val(), "ScrollBar.endpoint_gap"),
            (self.arrow_extent.get_val(), "ScrollBar.arrow_extent"),
        ] {
            non_negative(value, property)?;
        }
        if let Some(sensitivity) = self.sensitivity.get_val() {
            finite(sensitivity, "ScrollBar.sensitivity")?;
        }
        if let Some(step) = self.page_step.get_val() {
            non_negative(step, "ScrollBar.page_step")?;
        }
        Ok(())
    }

    pub fn geometry<D: ScrollAxis>(&self) -> anyhow::Result<Option<ScrollBarGeometry>> {
        self.geometry_with_sizes::<D>(
            self.viewport_size.get_val(),
            self.rail_size.get_val(),
            self.content_size.get_val(),
        )
    }

    pub fn geometry_with_sizes<D: ScrollAxis>(
        &self,
        viewport_size: (f32, f32),
        rail_size: Option<(f32, f32)>,
        content_size: (f32, f32),
    ) -> anyhow::Result<Option<ScrollBarGeometry>> {
        use crate::elements::geometry::validate_size;
        validate_size(viewport_size)?;
        validate_size(content_size)?;
        if let Some(size) = rail_size {
            validate_size(size)?;
        }
        self.validate_parameters()?;
        let show_endpoints = self.show_endpoints.get_val();
        let viewport = D::viewport(viewport_size);
        let content = D::content(content_size);
        let offset = self.visual_offset();
        let geometry = calculate_geometry(
            viewport,
            D::viewport(rail_size.unwrap_or(viewport_size)),
            content,
            offset,
            self.min_thumb.get_val(),
            if show_endpoints {
                self.endpoint_extent.get_val()
            } else {
                0.0
            },
            if show_endpoints {
                self.endpoint_gap.get_val()
            } else {
                0.0
            },
        )?;
        Ok(geometry.map(|geometry| {
            if self.round_thumb_length.get_val() {
                geometry.with_rounded_thumb(offset, content - viewport)
            } else {
                geometry
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_restart_uses_the_exact_overscroll_in_both_directions() {
        let mut spring = SpringState::new(0.5);
        for overscroll in [-1234.0, 1.0e100] {
            spring.set_overscroll(overscroll, 100.0);
            assert_eq!(spring.drag_start_offset(0.0), overscroll);
            assert!(spring.spring_offset.is_finite());
            assert!(spring.spring_offset.abs() <= 100.0);
            assert_eq!(spring.spring_offset.signum(), overscroll.signum() as f32);
        }
        spring.set_overscroll(0.0, 100.0);
        assert_eq!(spring.drag_start_offset(25.0), 25.0);
        assert_eq!(spring.spring_offset, 0.0);
    }
}
