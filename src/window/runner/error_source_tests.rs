use super::*;
use crate::window::multi_window::AppVisitor;

struct FailedClose;

impl App for FailedClose {
    type Args<'a> = ();

    fn init(&mut self, _: &EventLoopHandle, _: &AsyncExecutor, _: ()) -> anyhow::Result<()> {
        Ok(())
    }

    fn visit<V: AppVisitor>(&mut self, _: &mut V) -> anyhow::Result<()> {
        Ok(())
    }

    fn close_window_by_id(&mut self, _: PlatformWindowId) -> anyhow::Result<()> {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "close denied").into())
    }
}

#[test]
fn close_context_preserves_the_original_structured_error() {
    let error = dispatch_close_requested(
        &mut FailedClose,
        &mut None,
        PlatformWindowId::next().unwrap(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("close window error"));
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::PermissionDenied
    );
}
