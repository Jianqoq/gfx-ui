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
fn all_workspace_packages_offer_the_same_license_choice() {
    let metadata = metadata();
    for package in metadata["packages"].as_array().unwrap() {
        assert_eq!(
            package["license"], "MIT OR Apache-2.0",
            "unexpected license for {}",
            package["name"]
        );
    }
}

#[test]
fn cargo_targets_have_distinct_crate_roots() {
    let metadata = metadata();
    let package = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|package| package["name"] == "gfx_ui")
        .unwrap();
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
