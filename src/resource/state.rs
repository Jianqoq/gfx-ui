use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ResourceStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed,
}

/// Last successful data survives refresh and failure. Values/errors are UI-owned shared handles,
/// so neither snapshots nor bindings require the application's output type to implement Clone.
#[derive(Debug)]
pub enum ResourceState<T> {
    Idle,
    Loading {
        previous: Option<Rc<T>>,
    },
    Ready(Rc<T>),
    Failed {
        error: Rc<anyhow::Error>,
        previous: Option<Rc<T>>,
    },
}
impl<T> Clone for ResourceState<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Idle => Self::Idle,
            Self::Loading { previous } => Self::Loading {
                previous: previous.clone(),
            },
            Self::Ready(value) => Self::Ready(value.clone()),
            Self::Failed { error, previous } => Self::Failed {
                error: error.clone(),
                previous: previous.clone(),
            },
        }
    }
}
impl<T> ResourceState<T> {
    pub fn status(&self) -> ResourceStatus {
        match self {
            Self::Idle => ResourceStatus::Idle,
            Self::Loading { .. } => ResourceStatus::Loading,
            Self::Ready(_) => ResourceStatus::Ready,
            Self::Failed { .. } => ResourceStatus::Failed,
        }
    }
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            Self::Loading { previous } | Self::Failed { previous, .. } => previous.as_deref(),
            Self::Idle => None,
        }
    }
    pub fn error(&self) -> Option<&anyhow::Error> {
        if let Self::Failed { error, .. } = self {
            Some(error)
        } else {
            None
        }
    }
    pub(super) fn shared_value(&self) -> Option<Rc<T>> {
        match self {
            Self::Ready(value) => Some(value.clone()),
            Self::Loading { previous } | Self::Failed { previous, .. } => previous.clone(),
            Self::Idle => None,
        }
    }
}
