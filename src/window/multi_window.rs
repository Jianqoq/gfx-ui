use crate::build::WidgetTraceCollect;
use crate::{
    app::Window,
    build::Widget,
    elements::build::WidgetInit,
    utils::async_executor::AsyncExecutor,
    window::{platform_event_loop::EventLoopHandle, platform_window::PlatformWindowId},
};

/// Owns application initialization, window traversal, and hierarchical window shutdown.
///
/// Use `#[app(hierarchy: root_window, args: T)]` for the standard implementation. The declared
/// argument type must match the root window widget's [`WidgetInit::Args`].
pub trait App {
    /// Application-owned arguments forwarded by [`AppRunner::run`](super::runner::AppRunner::run).
    ///
    /// The lifetime permits initialization models that borrow configuration without requiring
    /// allocation or type erasure, matching [`WidgetInit::Args`](crate::build::WidgetInit::Args).
    type Args<'a>;

    /// Initializes the root window with the arguments supplied to [`AppRunner::run`].
    fn init(
        &mut self,
        event_loop: &EventLoopHandle,
        async_executor: &AsyncExecutor,
        args: Self::Args<'_>,
    ) -> anyhow::Result<()>;

    fn visit<V: AppVisitor>(&mut self, v: &mut V) -> anyhow::Result<()>;

    fn close_window_by_id(&mut self, target_id: PlatformWindowId) -> anyhow::Result<()> {
        let mut visitor = CloseByIdVisitor {
            target_id,
            closed: false,
        };
        self.visit(&mut visitor)?;
        Ok(())
    }
}

pub trait AppVisitor {
    fn visit<W: Widget + WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        slot: &mut Window<W>,
    ) -> crate::errors::Result<()>;
}

struct CloseByIdVisitor {
    target_id: PlatformWindowId,
    closed: bool,
}

impl AppVisitor for CloseByIdVisitor {
    fn visit<W: Widget + WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        slot: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        self.visit_window(slot)
    }
}

impl CloseByIdVisitor {
    fn visit_window<W: Widget + WidgetInit + 'static>(
        &mut self,
        slot: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        if self.closed {
            return Ok(());
        }
        if slot.is_window_id(self.target_id) {
            slot.close();
            self.closed = true;
        }

        Ok(())
    }
}
