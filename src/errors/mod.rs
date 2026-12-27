use std::any::TypeId;

use thiserror::Error;

use crate::ids::ElementId;

pub(crate) mod frame;
pub use frame::FrameErrorReporter;

#[cfg(test)]
mod frame_tests;

pub type Result<T> = std::result::Result<T, AppError>;

/// Failure-total collector for required cleanup, including widget and input retirement.
///
/// This is public only so generated code and component crates can share the framework's teardown
/// semantics. `record` flattens nested collectors, `finish` preserves a single error exactly, and
/// multiple failures remain inspectable in traversal order through [`Self::errors`].
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct TeardownErrors {
    errors: Vec<AppError>,
}

impl TeardownErrors {
    /// Preserve the primary failure and every required cleanup failure, without converting their
    /// source chains into display strings. Successful cleanup returns the original error.
    pub fn with_cleanup<E>(primary: E, cleanup: anyhow::Result<()>) -> E
    where
        E: Into<AppError> + From<anyhow::Error>,
    {
        match cleanup {
            Ok(()) => primary,
            Err(cleanup) => {
                let mut errors = Self::default();
                errors.record_error(primary.into());
                errors.record_error(cleanup.into());
                anyhow::Error::new(errors).into()
            }
        }
    }

    pub fn record<E>(&mut self, result: std::result::Result<(), E>)
    where
        E: Into<AppError>,
    {
        if let Err(error) = result {
            self.record_error(error.into());
        }
    }

    pub fn record_error(&mut self, error: AppError) {
        match error {
            AppError::Other(error) => match error.downcast::<Self>() {
                Ok(mut nested) => self.errors.append(&mut nested.errors),
                Err(error) => self.errors.push(AppError::Other(error)),
            },
            error => self.errors.push(error),
        }
    }

    pub fn errors(&self) -> &[AppError] {
        &self.errors
    }

    pub fn into_errors(self) -> Vec<AppError> {
        self.errors
    }

    pub fn finish(mut self) -> Result<()> {
        match self.errors.len() {
            0 => Ok(()),
            1 => Err(self.errors.pop().unwrap()),
            _ => Err(AppError::Other(anyhow::Error::new(self))),
        }
    }

    pub fn finish_anyhow(self) -> anyhow::Result<()> {
        self.finish().map_err(|error| match error {
            AppError::Other(error) => error,
            error => anyhow::Error::new(error),
        })
    }
}

impl std::fmt::Display for TeardownErrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} widget teardown operations failed", self.errors.len())?;
        for (index, error) in self.errors.iter().enumerate() {
            write!(f, "; #{index}: {error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for TeardownErrors {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.errors
            .first()
            .map(|error| error as &(dyn std::error::Error + 'static))
    }
}

/// A non-terminal reason why the current frame attempt must be repeated.
///
/// Retry reasons are deliberately separate from [`AppError`]: they are expected frame-transaction
/// control flow, while `AppError` represents a transaction that has actually failed.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum FrameRetryReason {
    #[error("a layout or visibility hook invalidated the prepared frame")]
    HookInvalidatedFrame,
    #[error("focus callbacks must be dispatched before frame recording")]
    InteractionDispatchRequired,
    #[error("{widget} widget({id:?}) scene must be updated before frame recording")]
    WidgetSceneNotUpdated { widget: &'static str, id: ElementId },
}

impl FrameRetryReason {
    pub fn element_id(&self) -> Option<ElementId> {
        match self {
            Self::WidgetSceneNotUpdated { id, .. } => Some(*id),
            Self::HookInvalidatedFrame | Self::InteractionDispatchRequired => None,
        }
    }
}

#[derive(Debug, Error)]
pub enum AppError {
    // The erased error is a source in its own right. A transparent wrapper skips its outermost
    // cause, losing concrete errors without another source at frame and component boundaries.
    #[error("{0}")]
    Other(#[from] anyhow::Error),

    #[error("SVG view box is not set before rendering")]
    SvgViewBoxNotSet { id: ElementId },

    #[error("window size must be non-zero, got {width}x{height}")]
    TextureZeroSize { width: u32, height: u32 },

    #[error("window size {width}x{height} exceeds GPU max texture dimension {max}")]
    TextureTooLarge { width: u32, height: u32, max: u32 },

    #[error("failed to request GPU adapter: {0}")]
    GpuAdapterRequest(String),

    #[error("failed to request GPU device: {0}")]
    GpuDeviceRequest(String),

    #[error("failed to acquire surface texture: {0}")]
    SurfaceTextureAcquire(String),

    #[error("message channel type not registered: {0:?}")]
    MessageTypeNotRegistered(TypeId),

    #[error("failed to send message: {0}")]
    MessageSend(String),

    #[error("failed to receive message: {0}")]
    MessageReceive(String),

    #[error("failed to parse SVG: {0}")]
    SvgParse(#[from] usvg::Error),

    #[error("failed to render SVG with tileink: {0}")]
    SvgRender(#[from] tileink::SvgError),

    #[error("failed to update retained scene: {0}")]
    RetainedScene(#[from] tileink::RetainedSceneError),

    #[error("invalid retained UI frame: {0}")]
    RetainedFrame(String),

    #[error("element {id:?} transform must be finite and invertible")]
    InvalidTransform { id: ElementId },

    #[error("frame did not stabilize after {attempts} render attempts; last retry: {last_retry}")]
    FrameDidNotStabilize {
        attempts: usize,
        #[source]
        last_retry: FrameRetryReason,
    },

    #[error("TreeView indent must be a positive odd integer (guide line centering), got {indent}")]
    TreeViewIndentNotOdd { indent: f32 },
}

impl AppError {
    /// Returns the element id when this error is tied to a specific widget.
    pub fn element_id(&self) -> Option<ElementId> {
        match self {
            Self::SvgViewBoxNotSet { id } | Self::InvalidTransform { id } => Some(*id),
            Self::FrameDidNotStabilize { last_retry, .. } => last_retry.element_id(),
            Self::Other(err) => err
                .downcast_ref::<HookError>()
                .map(|hook| hook.id)
                .or_else(|| {
                    err.downcast_ref::<frame::SharedFrameError>()
                        .and_then(|error| error.0.element_id())
                })
                .or_else(|| {
                    err.downcast_ref::<TeardownErrors>()
                        .and_then(|errors| errors.errors.first())
                        .and_then(AppError::element_id)
                }),
            _ => None,
        }
    }
}

/// Carries the element id for event-hook failures bubbled up as [`AppError::Other`].
#[derive(Debug)]
pub struct HookError {
    pub hook: &'static str,
    pub id: ElementId,
    pub source: anyhow::Error,
}

impl std::fmt::Display for HookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} failed for element {:?}: {}",
            self.hook, self.id, self.source
        )
    }
}

impl std::error::Error for HookError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.source.as_ref())
    }
}

/// Log a widget-related error, including its trace path when the hierarchy resolves the element.
pub fn log_app_error(err: &AppError, widget_trace: Option<&str>) {
    if let Some(trace) = widget_trace {
        log::error!("widget error: {err} at {trace}");
    } else if let Some(id) = err.element_id() {
        log::error!("widget error: {err} (element {id:?})");
    } else {
        log::error!("widget error: {err}");
    }
}

pub(crate) fn hook_error(hook: &'static str, id: ElementId, err: anyhow::Error) -> AppError {
    let wrapped = HookError {
        hook,
        id,
        source: err,
    };
    log::error!("{wrapped}");
    AppError::Other(anyhow::Error::from(wrapped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_id_from_unstabilized_widget_frame() {
        let id = ElementId::new(1);
        assert_eq!(
            AppError::FrameDidNotStabilize {
                attempts: 64,
                last_retry: FrameRetryReason::WidgetSceneNotUpdated { widget: "Text", id }
            }
            .element_id(),
            Some(id)
        );
        assert_eq!(AppError::SvgViewBoxNotSet { id }.element_id(), Some(id));
    }

    #[test]
    fn element_id_from_hook_error() {
        let id = ElementId::new(1);
        let err = hook_error("on_layout_update", id, anyhow::anyhow!("layout loop"));
        assert_eq!(err.element_id(), Some(id));
    }

    #[test]
    fn element_id_none_for_unrelated_errors() {
        assert!(
            AppError::FrameDidNotStabilize {
                attempts: 64,
                last_retry: FrameRetryReason::HookInvalidatedFrame,
            }
            .element_id()
            .is_none()
        );
    }

    #[test]
    fn retry_reason_reports_its_widget_without_an_application_error() {
        let id = ElementId::new(7);
        let reason = FrameRetryReason::WidgetSceneNotUpdated { widget: "Rect", id };
        assert_eq!(reason.element_id(), Some(id));
        assert!(reason.to_string().starts_with("Rect widget("));
    }

    #[test]
    fn teardown_errors_preserve_one_error_exactly() {
        let id = ElementId::new(19);
        let mut errors = TeardownErrors::default();
        errors.record(Err::<(), _>(AppError::InvalidTransform { id }));

        assert!(matches!(
            errors.finish(),
            Err(AppError::InvalidTransform { id: actual }) if actual == id
        ));
    }

    #[test]
    fn teardown_errors_aggregate_and_flatten_in_traversal_order() {
        let first = ElementId::new(23);
        let last = ElementId::new(29);
        let mut nested = TeardownErrors::default();
        nested.record(Err::<(), _>(AppError::InvalidTransform { id: first }));
        nested.record(Err::<(), _>(AppError::TextureZeroSize {
            width: 0,
            height: 7,
        }));

        let mut errors = TeardownErrors::default();
        errors.record(nested.finish());
        errors.record(Err::<(), _>(AppError::SvgViewBoxNotSet { id: last }));
        let error = errors.finish().unwrap_err();
        assert_eq!(error.element_id(), Some(first));
        let AppError::Other(error) = error else {
            panic!("multiple teardown failures must remain inspectable as one aggregate");
        };
        let aggregate = error
            .downcast_ref::<TeardownErrors>()
            .expect("teardown aggregate type");

        assert_eq!(aggregate.errors().len(), 3);
        assert!(matches!(
            aggregate.errors()[0],
            AppError::InvalidTransform { id } if id == first
        ));
        assert!(matches!(
            aggregate.errors()[1],
            AppError::TextureZeroSize {
                width: 0,
                height: 7
            }
        ));
        assert!(matches!(
            aggregate.errors()[2],
            AppError::SvgViewBoxNotSet { id } if id == last
        ));
        assert!(std::error::Error::source(aggregate).is_some());
    }
}
