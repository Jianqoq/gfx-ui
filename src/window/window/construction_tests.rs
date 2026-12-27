use super::*;
use crate::{elements::Rect, macros::component};

#[component(hierarchy: root)]
struct Root {
    #[child]
    root: Rect,
}

impl WidgetInit for Root {
    type Args<'a> = ();
}

#[test]
fn staged_window_construction_needs_no_native_backend() {
    let window = Window::<Root>::new(WindowConfig::default());
    assert!(window.state.is_none());
    assert!(window.last_window_id.is_none());
}

#[test]
fn open_window_state_keeps_the_renderer_and_widget_tree_off_the_call_stack() {
    // Returning an inline UI can exhaust the Windows main-thread stack. Check the actual
    // field so a change to Window's storage cannot leave this assertion passing by design.
    let window = Window::<Root>::new(WindowConfig::default());
    assert_eq!(
        std::mem::size_of_val(&window.state),
        std::mem::size_of::<usize>()
    );
    assert!(std::mem::size_of::<WindowState<Root>>() < 1024);
}

#[test]
fn missing_requested_font_is_an_io_error() {
    let path = std::env::temp_dir().join(format!("gfx-ui-missing-font-{}.ttf", std::process::id()));
    assert!(!path.exists());
    let error = Window::<Root>::new(WindowConfig::default())
        .load_font_files(&[&path])
        .err()
        .unwrap();
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::NotFound
    );
    assert!(error.to_string().contains(path.to_str().unwrap()));
}
