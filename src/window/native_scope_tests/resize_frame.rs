//! A configured viewport is not a successfully presented resize acknowledgement.
use super::*;
use crate::frame::FrameTransaction;
use crate::window::{frame_transaction, input_dispatch};
use std::{cell::Cell, time::Instant};

#[component(hierarchy: root)]
struct ResizeRoot {
    #[child]
    root: Rect,
}

impl WidgetInit for ResizeRoot {
    type Args<'a> = Rc<Cell<bool>>;

    fn init(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        fail: Self::Args<'_>,
    ) -> anyhow::Result<()> {
        self.root
            .width(pct(100.0))
            .height(pct(100.0))
            .color(Color::WHITE);
        self.root.on_viewport_resize(ctx, move |_| {
            anyhow::ensure!(!fail.get(), "rejected resized viewport");
            Ok(())
        });
        Ok(())
    }
}

pub(super) fn run(event_loop: &NativeEventLoop<AppEvent>, application: &AsyncExecutor) {
    let fail = Rc::new(Cell::new(false));
    let mut state = crate::window::window::WindowState::<ResizeRoot>::create(
        &config(),
        &[],
        event_loop.handle(),
        None,
        application,
        None,
    )
    .unwrap();
    // Renderer initialization has not presented a viewport.
    assert_eq!(state.ui.last_presented_size(), None);
    state.ui.init_widget(fail.clone()).unwrap();
    state.window.show().unwrap();
    assert!(matches!(
        frame_transaction::render_frame(&mut state, Instant::now()).unwrap(),
        FrameTransaction::Presented(())
    ));
    let previous = state.ui.last_presented_size().unwrap();
    let requested = (previous.0 + 32, previous.1 + 32);
    fail.set(true);
    assert!(!matches!(
        input_dispatch::request_resize(&mut state, requested).unwrap(),
        input_dispatch::ResizeRequest::Applied(_)
    ));
    let applied = state.window.raw_physical_size().unwrap();
    let error = frame_transaction::render_frame(&mut state, Instant::now()).unwrap_err();
    assert!(format!("{error:#}").contains("rejected resized viewport"));
    assert_eq!(state.ui.physical_size(), applied);
    assert_eq!(state.ui.last_presented_size(), Some(previous));
    assert!(!matches!(
        input_dispatch::request_resize(&mut state, applied).unwrap(),
        input_dispatch::ResizeRequest::Applied(_)
    ));

    fail.set(false);
    assert!(matches!(
        frame_transaction::render_frame(&mut state, Instant::now()).unwrap(),
        FrameTransaction::Presented(())
    ));
    assert_eq!(state.ui.last_presented_size(), Some(applied));
    assert!(matches!(
        input_dispatch::request_resize(&mut state, applied).unwrap(),
        input_dispatch::ResizeRequest::Applied(size) if size == applied
    ));
}
