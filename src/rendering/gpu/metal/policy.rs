use crate::rendering::config::{PresentMode, PresentationConfig};
pub(super) struct Policy {
    pub buffers: usize,
    pub in_flight: usize,
    pub vsync: bool,
}
impl Policy {
    pub fn new(config: PresentationConfig) -> anyhow::Result<Self> {
        let buffers = config.preferred_buffer_count.map_or(3, |n| n.get()) as usize;
        anyhow::ensure!(
            (2..=3).contains(&buffers),
            "CAMetalLayer requires two or three drawables"
        );
        let vsync = match config.mode {
            PresentMode::Auto | PresentMode::VSync => true,
            PresentMode::Immediate => false,
            PresentMode::Mailbox => {
                anyhow::bail!("CAMetalLayer does not expose Mailbox presentation")
            }
        };
        Ok(Self {
            buffers,
            in_flight: config.max_frames_in_flight.get() as usize,
            vsync,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU32;
    #[test]
    fn capacities_and_explicit_modes_are_independent() {
        let mut config = PresentationConfig {
            preferred_buffer_count: NonZeroU32::new(3),
            max_frames_in_flight: NonZeroU32::new(1).unwrap(),
            ..Default::default()
        };
        let policy = Policy::new(config).unwrap();
        assert_eq!((policy.buffers, policy.in_flight), (3, 1));
        assert!(policy.vsync);
        config.mode = PresentMode::Immediate;
        assert!(!Policy::new(config).unwrap().vsync);
        config.mode = PresentMode::Mailbox;
        assert!(Policy::new(config).is_err());
        config.mode = PresentMode::Auto;
        for n in [1, 4, u32::MAX] {
            config.preferred_buffer_count = NonZeroU32::new(n);
            assert!(Policy::new(config).is_err());
        }
    }
}
