//! Freeze physical GPU identity for separate-build pixel comparisons.
pub(super) fn identity(api: &str, name: &str, luid: &[u8]) -> anyhow::Result<()> {
    let actual: String = luid.iter().map(|byte| format!("{byte:02x}")).collect();
    let output = std::env::var_os("GFX_UI_BACKEND_CAPTURE_DIR");
    let expected = gpu_pin(std::env::var("TILEINK_NATIVE_GPU"))?;
    anyhow::ensure!(
        output.is_none() || expected.is_some(),
        "pixel export requires TILEINK_NATIVE_GPU"
    );
    if let Some(expected) = expected {
        anyhow::ensure!(
            actual == expected.to_ascii_lowercase(),
            "{api} selected GPU {actual}, expected {expected}"
        );
    }
    if let Some(output) = output {
        let output = std::path::PathBuf::from(output);
        std::fs::create_dir_all(&output)?;
        std::fs::write(
            output.join("gpu.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "api": api, "name": name, "physical_gpu_luid": actual
            }))?,
        )?;
    }
    Ok(())
}

/// Absence is optional configuration; malformed environment data is a real configuration error.
fn gpu_pin(value: Result<String, std::env::VarError>) -> anyhow::Result<Option<String>> {
    match value {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_pin_distinguishes_absence_from_invalid_environment_data() {
        assert_eq!(gpu_pin(Err(std::env::VarError::NotPresent)).unwrap(), None);
        assert_eq!(gpu_pin(Ok("0123".into())).unwrap().as_deref(), Some("0123"));
        let error =
            gpu_pin(Err(std::env::VarError::NotUnicode("invalid value".into()))).unwrap_err();
        assert!(matches!(
            error.downcast_ref::<std::env::VarError>(),
            Some(std::env::VarError::NotUnicode(_))
        ));
    }
}
