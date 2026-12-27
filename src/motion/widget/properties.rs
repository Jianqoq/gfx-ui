//! Sample native paint and shared presentation once through the same root style layer.
use super::*;
const CORNERS: [Property; 4] = [
    Property::BorderTopLeftRadius,
    Property::BorderTopRightRadius,
    Property::BorderBottomLeftRadius,
    Property::BorderBottomRightRadius,
];
impl<W: Widget + StyleExt> Motion<W> {
    pub(super) fn sync_native_properties(&mut self) -> anyhow::Result<(bool, f64)> {
        let native = self.view.motion_base_values();
        let mut visual = self.controller.native_visual();
        let uniform = visual.0.get(&Property::BorderRadius).copied();
        let mut radius = native
            .0
            .get(&Property::BorderRadius)
            .copied()
            .map(|value| [value; 4]);
        for (index, property) in CORNERS.into_iter().enumerate() {
            // Authored corner defaults must not override an animated uniform radius. An
            // explicitly animated corner does override it, matching CSS/Motion precedence.
            if let Some(value) = visual
                .0
                .get(&property)
                .copied()
                .or(uniform)
                .or_else(|| native.0.get(&property).copied())
            {
                radius.get_or_insert([0.0; 4])[index] = value;
            }
        }
        let own = super::super::shared_layout::Values {
            radius,
            rotate: self.controller.current(Property::Rotate)?,
        };
        let shared = self
            .controller
            .0
            .borrow()
            .shared
            .as_ref()
            .map(|member| member.state.clone());
        let mixed = if let Some(shared) = &shared {
            shared.set_values(own);
            shared.sample_values(own)?
        } else {
            own
        };
        if shared.is_some()
            && let Some(radius) = mixed.radius
        {
            for (property, value) in CORNERS.into_iter().zip(radius) {
                visual.0.insert(property, value);
            }
        }
        let slot = self.controller.0.borrow().presentation_slot;
        let changed = self.view.style_mut().set_motion(slot, visual);
        let changed = self
            .view
            .style_mut()
            .set_motion_auto(slot, self.controller.idle_auto())
            || changed;
        Ok((changed, mixed.rotate))
    }
}
