//! Native exposure must present an unchanged scene, without reviving a stalled frame.
use super::super::{WindowEventVisitor, redraw_starts_new_work};
use crate::{
    Color,
    app::{Window, WindowConfig, WindowFlags},
    build::{BuildContext, WidgetInit},
    elements::Rect,
    errors::{AppError, FrameRetryReason},
    frame::FrameAttempt,
    layout::StyleExt,
    macros::component,
    prelude::pct,
    utils::async_executor::AsyncExecutor,
    window::{
        app_event::AppEvent,
        automation::AutomationChangeHub,
        message::MessageBusBuilder,
        multi_window::AppVisitor,
        platform_event::{PlatformEvent, RedrawSource},
        platform_event_loop::NativeEventLoop,
    },
};
use std::time::{Duration, Instant};

#[component(hierarchy: root)]
struct StaticRoot {
    #[child]
    root: Rect,
}

impl WidgetInit for StaticRoot {
    type Args<'a> = ();

    fn init(self: &mut Box<Self>, _: &mut BuildContext, _: ()) -> anyhow::Result<()> {
        self.root
            .width(pct(100.0))
            .height(pct(100.0))
            .color(Color::WHITE);
        Ok(())
    }
}

#[test]
fn native_exposure_presents_a_scene_without_model_or_viewport_changes() {
    let events = NativeEventLoop::<AppEvent>::new().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (sender, _receiver) =
        MessageBusBuilder::new().build(events.create_proxy(), AutomationChangeHub::default());
    let executor = AsyncExecutor::new(runtime.handle().clone(), sender);
    let mut window = Window::<StaticRoot>::new(WindowConfig {
        title: "Unchanged native exposure regression".into(),
        logical_size: Some((160, 120)),
        flags: WindowFlags::RETAIN | WindowFlags::RESIZABLE,
        default_font: Some(crate::text_sys::family::Family::SansSerif),
        ..Default::default()
    });
    window.open(events.handle(), &executor, ()).unwrap();
    {
        let state = window.state.as_mut().unwrap();
        state.pending_viewport_resize = None;
        state.ui.redraw_signal.set(false);
        state.last_frame_time = Instant::now() - std::time::Duration::from_secs(1);
    }
    let expected = window.state.as_ref().unwrap().ui.physical_size();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if dispatch(&mut window, RedrawSource::NativeExposure) == Some(expected) {
            break;
        }
        assert!(
            window.state.as_ref().unwrap().ui.redraw_signal.get(),
            "exposure was discarded rather than admitted or deferred"
        );
        assert!(
            Instant::now() < deadline,
            "native exposure presentation stayed deferred"
        );
        std::thread::yield_now();
    }
    assert!(!redraw_starts_new_work(
        RedrawSource::NativeExposure,
        false,
        false
    ));
    assert!(!window.state.as_ref().unwrap().ui.redraw_signal.get());
    assert_eq!(
        dispatch(&mut window, RedrawSource::Native(7)),
        None,
        "a stale scheduler wake still cannot repaint an unchanged scene"
    );

    // A genuine exposure needs presentation, but cannot retry a scene whose
    // transaction exhausted its convergence bound without a model change.
    {
        let state = window.state.as_mut().unwrap();
        let error = state
            .frame_coordinator
            .run(
                &mut (),
                &state.ui.redraw_signal,
                |_, _| {
                    Ok(FrameAttempt::<()>::Retry(
                        FrameRetryReason::HookInvalidatedFrame,
                    ))
                },
                |_| {},
                |_| None,
            )
            .unwrap_err();
        assert!(matches!(error, AppError::FrameDidNotStabilize { .. }));
        state.last_frame_time = Instant::now() - Duration::from_secs(1);
    }
    assert_eq!(dispatch(&mut window, RedrawSource::NativeExposure), None);
    assert!(
        !window
            .state
            .as_mut()
            .unwrap()
            .frame_coordinator
            .begin_redraw(false)
    );
}

fn dispatch(window: &mut Window<StaticRoot>, source: RedrawSource) -> Option<(u32, u32)> {
    let mut visitor = WindowEventVisitor {
        target_id: window.id().unwrap(),
        event: Some(PlatformEvent::RedrawRequested(source)),
        presented_size: None,
        native_drag_request: None,
    };
    visitor.visit(window).unwrap();
    visitor.presented_size
}
