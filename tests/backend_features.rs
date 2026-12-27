//! Exercise the production build contract without invoking a compiler or requiring a GPU.
use std::process::Command;

#[path = "../build/platform.rs"]
mod platform;

#[test]
fn native_platform_and_backend_combinations_are_validated_together() {
    use platform::ConfigurationError::{
        BackendPlatformMismatch, BackendRequired, MultipleBackends, UnsupportedPlatform,
    };
    for target in ["windows", "macos", "linux", "freebsd", ""] {
        for mask in 0u32..8 {
            let expected = if !matches!(target, "windows" | "macos") {
                Err(UnsupportedPlatform)
            } else if mask == 0 {
                Err(BackendRequired)
            } else if mask.count_ones() > 1 {
                Err(MultipleBackends)
            } else if (target == "macos" && mask == 4) || (target == "windows" && mask != 4) {
                Ok(())
            } else {
                Err(BackendPlatformMismatch)
            };
            assert_eq!(
                platform::validate(target, mask & 1 != 0, mask & 2 != 0, mask & 4 != 0),
                expected,
                "target={target}, backend mask={mask}"
            );
        }
    }
}

#[test]
fn renderer_leaves_backend_selection_to_consumers_and_has_no_component_crate() {
    // Library defaults would add a second backend to the application's choice
    // because Cargo unifies dependency features across the workspace.
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    let package = |name: &str| packages.iter().find(|p| p["name"] == name).unwrap();
    {
        let name = "gfx_ui";
        let defaults = &package(name)["features"]["default"];
        assert!(
            defaults.is_null() || defaults.as_array().is_some_and(Vec::is_empty),
            "{name} must leave backend selection to the application"
        );
    }
    assert!(!packages.iter().any(|p| p["name"] == "gfx_components"));
    assert!(packages.iter().all(|p| {
        p["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["name"] != "gfx_components")
    }));
}
