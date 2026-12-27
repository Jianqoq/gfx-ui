use super::*;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    io::ErrorKind,
    sync::Mutex,
};

// The fixtures share the process-wide pointer reservation. Isolate scenarios
// while preserving contention between the UI loops within each scenario.
static DESKTOP: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Default)]
enum Behavior {
    #[default]
    Drive,
    NoEntry,
    NoDrive,
    DestroyOnTarget,
    DestroyOnRestore,
}

#[derive(Debug, PartialEq)]
enum Call {
    Move(ScreenPoint),
    Inject,
    Release,
    Cancel,
}

struct Platform<'a> {
    controller: &'a ResizeController,
    owner: PlatformWindowId,
    cursor: Cell<ScreenPoint>,
    active: Cell<bool>,
    posted_drive: Cell<Option<NativeResizeId>>,
    behavior: Cell<Behavior>,
    destroy_on_move: Cell<bool>,
    post_error: Cell<bool>,
    moves: RefCell<VecDeque<Result<(), ErrorKind>>>,
    inserted: Cell<u32>,
    release_ok: Cell<bool>,
    size: Cell<(u32, u32)>,
    calls: RefCell<Vec<Call>>,
    failures: RefCell<Vec<UiAutomationError>>,
    results: RefCell<Vec<anyhow::Result<(u32, u32)>>>,
}

impl<'a> Platform<'a> {
    fn new(controller: &'a ResizeController, owner: PlatformWindowId) -> Self {
        Self {
            controller,
            owner,
            cursor: Cell::new(ScreenPoint { x: 10, y: 20 }),
            active: Cell::new(false),
            posted_drive: Cell::new(None),
            behavior: Cell::default(),
            destroy_on_move: Cell::new(false),
            post_error: Cell::new(false),
            moves: RefCell::default(),
            inserted: Cell::new(2),
            release_ok: Cell::new(true),
            size: Cell::new((800, 600)),
            calls: RefCell::default(),
            failures: RefCell::default(),
            results: RefCell::default(),
        }
    }
}

impl ResizePlatform for Platform<'_> {
    fn native_mode_active(&self) -> anyhow::Result<bool> {
        Ok(self.active.get())
    }
    fn cursor_position(&self) -> anyhow::Result<ScreenPoint> {
        Ok(self.cursor.get())
    }
    fn move_cursor(&self, point: ScreenPoint) -> anyhow::Result<()> {
        self.calls.borrow_mut().push(Call::Move(point));
        if let Some(result) = self.moves.borrow_mut().pop_front() {
            result.map_err(|kind| std::io::Error::new(kind, "native cursor rejected"))?;
        }
        self.cursor.set(point);
        if self.destroy_on_move.take() {
            self.active.set(false);
            self.controller.destroyed(self.owner, self);
        }
        Ok(())
    }
    fn post_begin(&self, _: NativeResizeId) -> anyhow::Result<()> {
        if self.post_error.get() {
            Err(std::io::Error::new(ErrorKind::PermissionDenied, "native post rejected").into())
        } else {
            Ok(())
        }
    }
    fn post_drive(&self, request: NativeResizeId) -> anyhow::Result<()> {
        self.posted_drive.set(Some(request));
        Ok(())
    }
    fn run_native_loop(&self, _: ResizeEdge) -> anyhow::Result<()> {
        if matches!(self.behavior.get(), Behavior::NoEntry) {
            return Ok(());
        }
        self.active.set(true);
        self.controller.entered(self.owner, self);
        if !matches!(self.behavior.get(), Behavior::NoDrive) {
            self.destroy_on_move
                .set(matches!(self.behavior.get(), Behavior::DestroyOnTarget));
            if let Some(request) = self.posted_drive.take() {
                self.controller.drive(self.owner, request.0, self);
            }
        }
        if matches!(self.behavior.get(), Behavior::DestroyOnRestore) {
            self.destroy_on_move.set(true);
        }
        self.active.set(false);
        Ok(())
    }
    fn inject_completion(&self) -> Result<(), InputFailure> {
        self.calls.borrow_mut().push(Call::Inject);
        match self.inserted.get() {
            2 => Ok(()),
            inserted => Err(InputFailure {
                inserted,
                expected: 2,
                source: None,
            }),
        }
    }
    fn release_button(&self) -> Result<(), InputFailure> {
        self.calls.borrow_mut().push(Call::Release);
        if self.release_ok.get() {
            Ok(())
        } else {
            Err(InputFailure {
                inserted: 0,
                expected: 1,
                source: None,
            })
        }
    }
    fn cancel_native_loop(&self) {
        self.calls.borrow_mut().push(Call::Cancel);
        self.active.set(false);
    }
    fn client_size(&self) -> anyhow::Result<(u32, u32)> {
        Ok(self.size.get())
    }
    fn failed(&self, _: NativeResizeId, error: UiAutomationError) {
        self.failures.borrow_mut().push(error);
    }
    fn finished(&self, _: NativeResizeId, result: anyhow::Result<(u32, u32)>) {
        self.results.borrow_mut().push(result);
    }
}

fn plan() -> ResizePlan {
    ResizePlan::new(
        ScreenRect {
            left: 0,
            top: 0,
            right: 640,
            bottom: 480,
        },
        (800, 480),
        ResizeEdge::Right,
    )
    .unwrap()
}

#[test]
fn another_ui_thread_can_acquire_the_pointer_only_after_owner_teardown() {
    let _desktop = DESKTOP.lock().unwrap();
    let controller = ResizeController::default();
    let platform = Platform::new(&controller, PlatformWindowId::next().unwrap());
    controller.start(platform.owner, plan(), &platform).unwrap();
    let try_other_thread = || {
        std::thread::spawn(|| {
            let controller = ResizeController::default();
            let platform = Platform::new(&controller, PlatformWindowId::next().unwrap());
            controller.start(platform.owner, plan(), &platform)
        })
        .join()
        .unwrap()
    };
    let error = try_other_thread().unwrap_err();
    assert!(matches!(
        error.downcast_ref::<ResizeError>(),
        Some(ResizeError::Busy)
    ));
    controller.destroyed(platform.owner, &platform);
    try_other_thread().unwrap();
}

#[test]
fn native_request_owns_one_pointer_and_retires_stale_messages() {
    let _desktop = DESKTOP.lock().unwrap();
    let controller = ResizeController::default();
    let first = Platform::new(&controller, PlatformWindowId::next().unwrap());
    let second = Platform::new(&controller, PlatformWindowId::next().unwrap());
    let original = first.cursor.get();
    let request = controller.start(first.owner, plan(), &first).unwrap();
    let independent = ResizeController::default();
    let other_loop = Platform::new(&independent, PlatformWindowId::next().unwrap());
    let competing = independent
        .start(other_loop.owner, plan(), &other_loop)
        .unwrap_err();
    assert!(matches!(
        competing.downcast_ref::<ResizeError>(),
        Some(ResizeError::Busy)
    ));
    assert_eq!(
        first.cursor.get(),
        original,
        "posting work must not move the cursor"
    );
    assert!(controller.start(second.owner, plan(), &second).is_err());
    controller.begin(second.owner, request.0, &second);
    assert!(second.calls.borrow().is_empty());
    let (low, high) = request.message_parts();
    controller.begin(
        first.owner,
        native_identity::identity_from_message(low, high),
        &first,
    );
    assert_eq!(first.results.borrow()[0].as_ref().unwrap(), &(800, 600));
    assert_eq!(first.cursor.get(), original);
    assert!(
        independent
            .start(other_loop.owner, plan(), &other_loop)
            .is_ok()
    );
    independent.destroyed(other_loop.owner, &other_loop);
    let calls = first.calls.borrow().len();
    controller.drive(first.owner, request.0, &first);
    assert_eq!(first.calls.borrow().len(), calls);

    let replacement = controller.start(second.owner, plan(), &second).unwrap();
    assert_ne!(request, replacement);
    controller.begin(second.owner, request.0, &second);
    assert!(second.calls.borrow().is_empty());
    controller.destroyed(second.owner, &second);
    assert!(matches!(
        &second.failures.borrow()[0],
        UiAutomationError::WindowClosed
    ));
    assert!(second.results.borrow()[0].is_err());
    assert!(second.calls.borrow().is_empty());
    assert!(controller.start(first.owner, plan(), &first).is_ok());
}

#[test]
fn rejected_start_and_native_entry_preserve_real_failures_and_cleanup() {
    let _desktop = DESKTOP.lock().unwrap();
    let controller = ResizeController::default();
    let platform = Platform::new(&controller, PlatformWindowId::next().unwrap());
    platform.post_error.set(true);
    let error = controller
        .start(platform.owner, plan(), &platform)
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        ErrorKind::PermissionDenied
    );
    assert!(platform.calls.borrow().is_empty());
    platform.post_error.set(false);
    let request = controller.start(platform.owner, plan(), &platform).unwrap();
    platform
        .moves
        .borrow_mut()
        .extend([Err(ErrorKind::PermissionDenied), Err(ErrorKind::BrokenPipe)]);
    controller.begin(platform.owner, request.0, &platform);
    let results = platform.results.borrow();
    let errors = results[0]
        .as_ref()
        .unwrap_err()
        .downcast_ref::<crate::errors::TeardownErrors>()
        .unwrap();
    assert_eq!(errors.errors().len(), 2);
    drop(results);

    for behavior in [Behavior::NoEntry, Behavior::NoDrive] {
        let platform = Platform::new(&controller, PlatformWindowId::next().unwrap());
        platform.behavior.set(behavior);
        let original = platform.cursor.get();
        let request = controller.start(platform.owner, plan(), &platform).unwrap();
        controller.begin(platform.owner, request.0, &platform);
        assert!(platform.results.borrow()[0].is_err());
        assert_eq!(platform.cursor.get(), original);
    }
    for size in [(0, 600), (800, 0), (0, 0)] {
        let platform = Platform::new(&controller, PlatformWindowId::next().unwrap());
        platform.size.set(size);
        let original = platform.cursor.get();
        let request = controller.start(platform.owner, plan(), &platform).unwrap();
        controller.begin(platform.owner, request.0, &platform);
        assert!(matches!(
            platform.results.borrow()[0]
                .as_ref()
                .unwrap_err()
                .downcast_ref::<ResizeError>(),
            Some(ResizeError::EmptyClient)
        ));
        assert_eq!(platform.cursor.get(), original);
        assert!(matches!(
            platform.failures.borrow().last(),
            Some(UiAutomationError::ActionFailed(_))
        ));
    }
}

#[test]
fn partial_input_releases_the_button_and_preserves_every_cleanup_failure() {
    let _desktop = DESKTOP.lock().unwrap();
    for inserted in [0, 1] {
        let controller = ResizeController::default();
        let platform = Platform::new(&controller, PlatformWindowId::next().unwrap());
        platform.inserted.set(inserted);
        platform.release_ok.set(false);
        let original = platform.cursor.get();
        let request = controller.start(platform.owner, plan(), &platform).unwrap();
        controller.begin(platform.owner, request.0, &platform);
        assert!(matches!(
            &platform.failures.borrow()[0],
            UiAutomationError::ActionFailed(_)
        ));
        let releases = platform
            .calls
            .borrow()
            .iter()
            .filter(|call| matches!(call, Call::Release))
            .count();
        assert_eq!(releases, if inserted == 1 { 2 } else { 0 });
        let results = platform.results.borrow();
        let error = results[0].as_ref().unwrap_err();
        if inserted == 1 {
            assert_eq!(
                error
                    .downcast_ref::<crate::errors::TeardownErrors>()
                    .unwrap()
                    .errors()
                    .len(),
                3
            );
        } else {
            assert_eq!(error.downcast_ref::<InputFailure>().unwrap().inserted, 0);
        }
        assert_eq!(platform.cursor.get(), original);
    }
}

#[test]
fn destruction_during_cursor_movement_cannot_inject_into_a_retired_owner() {
    let _desktop = DESKTOP.lock().unwrap();
    for behavior in [Behavior::DestroyOnTarget, Behavior::DestroyOnRestore] {
        let controller = ResizeController::default();
        let platform = Platform::new(&controller, PlatformWindowId::next().unwrap());
        platform.behavior.set(behavior);
        let original = platform.cursor.get();
        let request = controller.start(platform.owner, plan(), &platform).unwrap();
        controller.begin(platform.owner, request.0, &platform);
        assert_eq!(
            platform.calls.borrow().contains(&Call::Inject),
            matches!(behavior, Behavior::DestroyOnRestore)
        );
        assert!(platform.results.borrow()[0].is_err());
        assert_eq!(platform.cursor.get(), original);
        assert!(matches!(
            &platform.failures.borrow()[0],
            UiAutomationError::WindowClosed
        ));
    }
}
