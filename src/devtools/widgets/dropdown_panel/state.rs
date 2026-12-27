//! Accepted dropdown measurements and their reactive animation projections.
use crate::devtools::widgets::{popover::PopoverPlacement, popup_motion};
use gfx_ui::{
    lib::taffy::Dimension,
    rendering::backend::kurbo::Affine,
    var::{DerivedCell, StateCell, batch},
};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct PanelGeometry {
    list_height: f32,
    chrome_height: f64,
    max_height: Option<f32>,
    panel_height: f32,
    viewport_height: f32,
    measured: bool,
}

impl PanelGeometry {
    pub(super) fn panel_height(self) -> f32 {
        self.panel_height
    }

    /// Inputs have been validated at their write boundary. Cap in f64 before requiring an f32
    /// layout output: large finite content and chrome can still have a valid bounded viewport.
    fn resolve(self) -> anyhow::Result<Self> {
        let natural_height = f64::from(self.list_height) + self.chrome_height;
        let panel_height = match self.max_height {
            Some(maximum) => natural_height.min(f64::from(maximum)),
            None => natural_height,
        };
        let height =
            crate::devtools::widgets::geometry::f32_value(panel_height, "dropdown.panel_height")?;
        // A legitimate chrome reservation can exhaust the viewport. Its remaining extent is
        // bounded by the already checked panel height, so narrowing cannot overflow.
        Ok(Self {
            panel_height: height,
            viewport_height: (panel_height - self.chrome_height).max(0.0) as f32,
            ..self
        })
    }
}

/// Owned panel state captured by open/close event hooks.
#[derive(Clone)]
pub(crate) struct DropdownPanelState {
    pub(crate) bg_x: StateCell<f64>,
    pub(crate) bg_y: StateCell<f64>,
    geometry: StateCell<PanelGeometry>,
    pub(crate) bg_h: DerivedCell<Dimension>,
    pub(crate) transform: DerivedCell<Affine>,
    pub(crate) placement: StateCell<PopoverPlacement>,
    pub(crate) presented: StateCell<bool>,
    pub(crate) motion_installed: std::rc::Rc<std::cell::Cell<bool>>,
    /// Written only by the checked fixed 0..1 animation track and its exact endpoints.
    pub(crate) progress: StateCell<f32>,
    pub(crate) scroll_viewport_dimension: DerivedCell<Dimension>,
}

impl DropdownPanelState {
    pub(crate) fn new(bg_x: StateCell<f64>, bg_y: StateCell<f64>) -> Self {
        let geometry = StateCell::new(PanelGeometry::default());
        let progress = StateCell::new(1.0_f32);
        let placement = StateCell::new(PopoverPlacement::BottomStart);
        let bg_h = DerivedCell::computed_eq([geometry.dependency()], {
            let geometry = geometry.clone();
            move || {
                let geometry = geometry.get_val();
                // The first visible layout must measure intrinsic content, including an empty
                // list. Only a successful measurement switches auto to an explicit length.
                if geometry.measured {
                    Dimension::length(geometry.panel_height)
                } else {
                    Dimension::auto()
                }
            }
        });
        let transform = DerivedCell::computed_eq(
            [
                bg_x.dependency(),
                bg_y.dependency(),
                geometry.dependency(),
                placement.dependency(),
                progress.dependency(),
            ],
            {
                let (x, y, geometry, placement, progress) = (
                    bg_x.clone(),
                    bg_y.clone(),
                    geometry.clone(),
                    placement.clone(),
                    progress.clone(),
                );
                move || {
                    Affine::translate((x.get_val(), y.get_val()))
                        * popup_motion::transform(
                            placement.get_val(),
                            (0.0, geometry.get_val().panel_height),
                            progress.get_val(),
                        )
                }
            },
        );
        let scroll_viewport_dimension = DerivedCell::computed_eq([geometry.dependency()], {
            let geometry = geometry.clone();
            move || {
                let geometry = geometry.get_val();
                if geometry.measured {
                    Dimension::length(geometry.viewport_height)
                } else {
                    Dimension::auto()
                }
            }
        });
        Self {
            bg_x,
            bg_y,
            geometry,
            bg_h,
            transform,
            placement,
            presented: StateCell::new(false),
            motion_installed: Default::default(),
            progress,
            scroll_viewport_dimension,
        }
    }

    pub(crate) fn panel_height(&self) -> f32 {
        self.geometry.get_val().panel_height
    }

    /// The final inner height remains stable while the outer panel is being revealed.
    pub(crate) fn viewport_height(&self) -> f32 {
        self.geometry.get_val().viewport_height
    }

    pub(crate) fn set_max_height(&self, max_height: Option<f32>) -> anyhow::Result<()> {
        if let Some(maximum) = max_height {
            crate::devtools::widgets::geometry::non_negative(maximum, "dropdown.max_height")?;
        }
        let geometry = PanelGeometry {
            max_height,
            ..self.geometry.get_val()
        }
        .resolve()?;
        self.geometry.set_if_changed(geometry);
        Ok(())
    }

    /// Prepare without publishing so a failed anchor lookup cannot leave a new height paired
    /// with an old position. Invalid geometry is an error, never a collapsed panel.
    pub(crate) fn prepare_geometry(
        &self,
        list_height: f32,
        chrome_height: f64,
    ) -> anyhow::Result<PanelGeometry> {
        crate::devtools::widgets::geometry::non_negative(list_height, "dropdown.list_height")?;
        anyhow::ensure!(
            chrome_height.is_finite() && chrome_height >= 0.0,
            "dropdown.chrome_height must be finite and nonnegative, got {chrome_height}"
        );
        PanelGeometry {
            list_height,
            chrome_height,
            measured: true,
            ..self.geometry.get_val()
        }
        .resolve()
    }

    pub(crate) fn commit_geometry(&self, geometry: PanelGeometry, position: super::PanelPosition) {
        batch(|| {
            self.geometry.set_if_changed(geometry);
            self.commit_position(position);
        });
    }
    pub(crate) fn commit_position(&self, position: super::PanelPosition) {
        batch(|| {
            self.bg_x.set_if_changed(position.translation.0);
            self.bg_y.set_if_changed(position.translation.1);
            self.placement.set_if_changed(position.placement);
        });
    }
}

#[cfg(test)]
mod tests;
