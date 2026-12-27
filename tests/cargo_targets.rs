//! Check workspace metadata without compiling optional targets.
use std::{collections::HashMap, process::Command};

fn metadata() -> serde_json::Value {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--offline",
            "--no-deps",
            "--format-version",
            "1",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn workspace_packages_respect_distribution_and_backend_boundaries() {
    let metadata = metadata();
    let packages = metadata["packages"].as_array().unwrap();
    for package in packages {
        assert_eq!(
            package["license"], "MIT OR Apache-2.0",
            "unexpected license for {}",
            package["name"]
        );
        assert_ne!(package["name"], "gfx_components");
        assert!(
            package["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .all(|d| d["name"] != "gfx_components")
        );
    }
    let package = packages
        .iter()
        .find(|package| package["name"] == "gfx_ui")
        .unwrap();
    // Cargo unifies features, so enabling a backend by default would conflict with consumers.
    let defaults = &package["features"]["default"];
    assert!(
        defaults.is_null() || defaults.as_array().is_some_and(Vec::is_empty),
        "gfx_ui must leave backend selection to the application"
    );
    let mut roots = HashMap::new();
    for target in package["targets"].as_array().unwrap() {
        let source = target["src_path"].as_str().unwrap();
        let name = target["name"].as_str().unwrap();
        assert!(
            roots.insert(source, name).is_none(),
            "Cargo target {name} reuses crate root {source}; a harness-free target strips #[test] functions and leaves unused imports"
        );
    }
}

#[test]
fn rust_analyzer_selects_one_native_backend() {
    // Without a backend the editor removes every GPU implementation during cfg expansion.
    let settings: serde_json::Value =
        serde_json::from_str(include_str!("../.vscode/settings.json")).unwrap();
    let features = settings["rust-analyzer.cargo.features"]
        .as_array()
        .expect("rust-analyzer needs an explicit feature list");
    let backends = features
        .iter()
        .filter(|feature| matches!(feature.as_str(), Some("dx12" | "vulkan" | "metal")))
        .count();
    assert_eq!(backends, 1, "select one backend for rust-analyzer");
}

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
