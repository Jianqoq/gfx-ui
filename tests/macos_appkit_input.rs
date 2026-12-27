#![cfg(target_os = "macos")]
use std::{path::PathBuf, process::Command};

#[test]
fn native_windows_route_pointer_coordinates_and_accept_focus() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let executable = std::env::temp_dir().join(format!("gfx-appkit-input-{}", std::process::id()));
    let build = Command::new("xcrun")
        .args(["clang", "-fobjc-arc", "-fblocks"])
        .arg(root.join("tests/macos_appkit_input.m"))
        .args(["-framework", "AppKit", "-framework", "QuartzCore", "-o"])
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    // AppKit requires main; a child executable avoids libtest's worker thread.
    let run = Command::new(&executable).output().unwrap();
    std::fs::remove_file(&executable).unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
