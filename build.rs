#[path = "build/platform.rs"]
mod platform;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Cargo's target metadata is required; host defaults are incorrect when cross-compiling.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS")?;
    platform::validate(
        &target_os,
        cfg!(feature = "dx12"),
        cfg!(feature = "vulkan"),
        cfg!(feature = "metal"),
    )
    .map_err(|error| format!("{error} (requested target: {target_os})"))?;
    println!("cargo:rerun-if-changed=build/platform.rs");
    if target_os == "macos" {
        cc::Build::new()
            .file("src/window/macos/appkit.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("gfx_appkit");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rerun-if-changed=src/window/macos/appkit.m");
        println!("cargo:rerun-if-changed=src/window/macos/appkit.h");
        println!("cargo:rerun-if-changed=src/window/macos/view.m");
        println!("cargo:rerun-if-changed=src/window/macos/placement.m");
        println!("cargo:rerun-if-changed=src/window/macos/chrome.m");
        println!("cargo:rerun-if-changed=src/window/macos/menu.m");
    }
    Ok(())
}
