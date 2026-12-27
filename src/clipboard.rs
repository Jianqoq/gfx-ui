//! Small cross-platform text clipboard boundary shared by framework controls.

#[cfg(feature = "native-window-tests")]
pub(crate) mod isolated;

/// Replace the system clipboard text.
pub fn set_text(text: impl Into<String>) -> anyhow::Result<()> {
    let text = text.into();
    #[cfg(feature = "native-window-tests")]
    let Some(text) = isolated::write(text) else {
        return Ok(());
    };
    arboard::Clipboard::new()?.set_text(text)?;
    Ok(())
}

/// Read the current system clipboard text.
pub fn get_text() -> anyhow::Result<String> {
    #[cfg(feature = "native-window-tests")]
    if let Some(result) = isolated::read() {
        return result;
    }
    Ok(arboard::Clipboard::new()?.get_text()?)
}
