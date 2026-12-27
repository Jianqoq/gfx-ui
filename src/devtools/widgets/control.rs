use gfx_ui::{
    build::InteractionHandle,
    var::{StateCell, WatchHandle},
};

/// Component-owned reactive availability shared by semantic controls.
///
/// The watch belongs here rather than in `ElementBase`: primitive elements remain lightweight,
/// while controls can bind an application state directly to their semantic hit target.
pub(crate) struct ControlAvailability {
    enabled: StateCell<bool>,
    watch: WatchHandle,
}

impl Default for ControlAvailability {
    fn default() -> Self {
        Self {
            enabled: StateCell::new(true),
            watch: WatchHandle::default(),
        }
    }
}

impl ControlAvailability {
    pub(crate) fn bind(
        &mut self,
        enabled: Option<&StateCell<bool>>,
        interaction: InteractionHandle,
    ) {
        self.enabled = enabled.cloned().unwrap_or_else(|| StateCell::new(true));
        let update_interaction = move |enabled| interaction.set_enabled(enabled);
        update_interaction(self.enabled.get_val());
        self.watch = self.enabled.watch(update_interaction);
    }

    pub(crate) fn state(&self) -> &StateCell<bool> {
        &self.enabled
    }

    #[cfg(test)]
    pub(crate) fn set(&self, enabled: bool) {
        self.enabled.set_if_changed(enabled);
    }

    #[cfg(test)]
    pub(crate) fn get(&self) -> bool {
        self.enabled.get_val()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gfx_ui::build::ElementBase;

    #[test]
    fn availability_binding_updates_and_can_detach_from_external_state() {
        let external = StateCell::new(true);
        let base = ElementBase::new();
        let interaction = base.interaction_handle();
        let mut availability = ControlAvailability::default();

        availability.bind(Some(&external), interaction.clone());
        external.set(false);
        assert!(!interaction.is_enabled());

        availability.bind(None, interaction.clone());
        assert!(interaction.is_enabled());
        external.set(true);
        external.set(false);
        assert!(interaction.is_enabled());

        availability.set(false);
        assert!(!availability.get());
        assert!(!interaction.is_enabled());
    }
}
