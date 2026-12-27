//! AppKit acceptance must start on main; the library retains its ordinary compilation mode.
#[cfg(target_os = "macos")]
fn main() {
    gfx_ui::testing::run_native_window_acceptance();
    println!("macOS window backend acceptance passed");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
