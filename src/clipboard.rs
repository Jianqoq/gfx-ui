//! Small cross-platform text clipboard boundary shared by framework controls.

/// Replace the system clipboard text.
pub fn set_text(text: impl Into<String>) -> anyhow::Result<()> {
    arboard::Clipboard::new()?.set_text(text.into())?;
    Ok(())
}

/// Read the current system clipboard text.
pub fn get_text() -> anyhow::Result<String> {
    Ok(arboard::Clipboard::new()?.get_text()?)
}
