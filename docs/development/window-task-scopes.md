# Window task scopes

Every open window lifetime owns a fresh `AsyncExecutor::child_scope()` derived from the executor
passed to `Window::open`. Closing or dropping that window cancels its scope and all descendant
requests; the parent and sibling scopes keep running. Reopening creates a new child, while retained
clones of the retired executor remain cancelled. Parent cancellation still propagates to every
child, including children created after cancellation. Runtime and typed message bus are shared.

This fixes the ownership root cause: ordinary windows previously stored a clone of the application
executor, so closing one cancelled application work and other windows. Devtools had a separate
root-executor workaround, yet visitors still supplied the application executor to its callbacks.
All windows now follow one lifecycle invariant, and that workaround is removed.

## Choosing a scope

- `EventCtx::async_executor()` uses the current window's scope, including native pointer/keyboard/
  command/accessibility events, mounted/layout callbacks and `UiAutomation` actions.
- `Window::async_executor()` returns that same scope while open, or `None` while closed. Clone it
  when a message callback also needs to mutably access the window's widget.
- Application message handlers receive the application executor. Use it for document/session work
  that must outlive an individual window; use an open window's executor for window-local requests.
- `AsyncResource::load` inherits its supplied scope. Keeping a resource handle alive does not
  prevent window cancellation. The current cancellation completion settles it to its retained
  value or Idle; already-queued results cannot override the cancelled scope.

`WindowState::drop` cancels before its UI/platform fields are released. This covers explicit close,
direct owner destruction and an error during widget initialization or the first frame. Cancellation
must not depend only on `Window::close`, because some owners never reach that method. Internal
window visitors and frame transactions select the stored executor rather than accepting an
external one; an application-scope parameter must not reappear at those routing boundaries.

Independent offscreen captures retain their existing UI/scene isolation and use the owning
window's scope for callbacks. Cancellation changes neither frame scheduling nor rendering policy.
Blocking work already running cannot be forcibly stopped; it must cooperate with a cancellation
token as described in [asynchronous resources](async-resources.md).

## Registered and one-shot tasks

`spawn_task(id, factory)` and `spawn_automation_task(id, factory)` register reusable factories that
start each time the window opens. `start_task(id) -> bool` starts a registered factory in the
current scope and replaces its preceding run. It returns false for a closed/cancelled window or an
unknown id. `cancel_task(id)` cancels the current run without disabling the factory. Replacing or
dropping a registration cancels its run too.

Every run has a fresh child token. Reusing the registration's first cancelled token previously
made `cancel_task` followed by `start_task` immediately cancel the replacement. Fresh per-run
identity fixes that lifecycle bug, and cancellation wins over polling a replaced queued future.
The factory executes on the UI thread, as before; the future runs on the shared runtime.
Cancellation cannot retract messages already sent by raw tasks. Use `AsyncResource` or an
application generation check when late results must be rejected.

`window.spawn_async_task(factory) -> bool` schedules one unregistered task and reports false while
the window is closed or cancelled. Neither task method accepts an external executor anymore:
callers choose application-lifetime work explicitly with `application_executor.spawn(...)`.

## Regression coverage

Unit tests cover sibling isolation, parent propagation, cancelled-parent child creation, shared
message delivery, task restart, replacement, registration drop and pending-future destruction.
The task-restart test was observed failing before the fresh-token fix.

The opt-in main-thread native acceptance fixture opens two real windows, records tokens inside
mounted/layout/native-command/pointer/automation callbacks, and verifies all first-window tokens
are cancelled on close while the second window and application remain live. It keeps resource
owners alive to exercise their actual cancellation/message delivery, checks failed first frames,
reopening, direct owner drop, registered tasks and closed/cancelled task APIs. The original
close-one-window test was observed failing before scope isolation.

```sh
RAYON_NUM_THREADS=1 TOKIO_WORKER_THREADS=1 cargo test --release -p gfx_ui --features metal --lib -- --test-threads=1
MTL_DEBUG_LAYER=1 RAYON_NUM_THREADS=1 TOKIO_WORKER_THREADS=1 cargo test --release -p gfx_ui --features metal,native-window-tests --test macos_window_backend
```

AppKit acceptance runs on the process main thread; it is a harness-free target. Keep interactive
window checks sequential so native focus changes do not interfere with each other.
