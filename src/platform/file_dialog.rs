//! Common file dialog options and native selection.

#[cfg(windows)]
mod windows;

/// Options for selecting existing files in the native Open dialog.
#[derive(Clone, Copy, Debug, Default)]
pub struct OpenFileOptions<'a> {
    pub title: Option<&'a str>,
    pub multiple: bool,
    /// Suggested extensions, without a wildcard. A leading dot is optional.
    pub extensions: &'a [&'a str],
}

use std::path::PathBuf;

pub(crate) fn open(
    window: &crate::window::platform_window::PlatformWindow,
    options: OpenFileOptions<'_>,
) -> anyhow::Result<Option<Vec<PathBuf>>> {
    #[cfg(windows)]
    {
        windows::open(window, options)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, options);
        anyhow::bail!("The native file chooser is unavailable on this platform")
    }
}
