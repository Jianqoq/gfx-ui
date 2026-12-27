//! A failed reconfiguration may have released the old target. Keep that failure
//! terminal so neither a later frame nor an independent capture can reuse it.
#[derive(Default)]
pub(super) struct Configuration {
    failure: Option<String>,
}

impl Configuration {
    pub fn check(&self) -> anyhow::Result<()> {
        match &self.failure {
            Some(failure) => anyhow::bail!("native surface configuration failed: {failure}"),
            None => Ok(()),
        }
    }

    pub fn complete<T>(&mut self, result: anyhow::Result<T>) -> anyhow::Result<T> {
        self.check()?;
        result.map_err(|error| {
            let failure = format!("{error:#}");
            let error = anyhow::anyhow!("native surface configuration failed: {failure}");
            self.failure = Some(failure);
            error
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Configuration;

    #[test]
    fn deferred_preflight_is_not_a_terminal_failure() {
        use crate::frame::{FrameAttempt, FrameDeferReason};
        let mut configuration = Configuration::default();
        assert!(matches!(
            configuration
                .complete(Ok(FrameAttempt::<()>::Deferred(FrameDeferReason::Timeout)))
                .unwrap(),
            FrameAttempt::Deferred(FrameDeferReason::Timeout)
        ));
        configuration.check().unwrap();
        assert!(matches!(
            configuration
                .complete(Ok(FrameAttempt::Complete(())))
                .unwrap(),
            FrameAttempt::Complete(())
        ));
    }

    #[test]
    fn configuration_failure_is_terminal_even_after_a_success() {
        let mut configuration = Configuration::default();
        configuration.complete(Ok(())).unwrap();
        let first = configuration
            .complete::<()>(Err(anyhow::anyhow!("target allocation failed")))
            .unwrap_err()
            .to_string();
        assert_eq!(configuration.check().unwrap_err().to_string(), first);
        assert_eq!(
            configuration.complete(Ok(())).unwrap_err().to_string(),
            first
        );
    }
}
