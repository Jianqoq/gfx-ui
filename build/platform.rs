//! Validate the actual native platform before compiling platform-dependent library interfaces.
use std::fmt;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum ConfigurationError {
    UnsupportedPlatform,
    BackendRequired,
    MultipleBackends,
    BackendPlatformMismatch,
}

impl fmt::Display for ConfigurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnsupportedPlatform => "gfx_ui native windows currently support Windows and macOS",
            Self::BackendRequired => "gfx_ui requires exactly one backend feature: dx12, vulkan, or metal",
            Self::MultipleBackends => "gfx_ui backend features are mutually exclusive; use --no-default-features --features <backend>",
            Self::BackendPlatformMismatch => "gfx_ui supports DX12/Vulkan on Windows and Metal on macOS",
        })
    }
}

pub(super) fn validate(
    target: &str,
    dx12: bool,
    vulkan: bool,
    metal: bool,
) -> Result<(), ConfigurationError> {
    if !matches!(target, "windows" | "macos") {
        return Err(ConfigurationError::UnsupportedPlatform);
    }
    match (dx12, vulkan, metal) {
        (false, false, false) => Err(ConfigurationError::BackendRequired),
        (true, false, false) | (false, true, false) if target == "windows" => Ok(()),
        (false, false, true) if target == "macos" => Ok(()),
        (true, false, false) | (false, true, false) | (false, false, true) => {
            Err(ConfigurationError::BackendPlatformMismatch)
        }
        _ => Err(ConfigurationError::MultipleBackends),
    }
}
