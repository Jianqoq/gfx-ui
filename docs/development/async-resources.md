# Application-owned asynchronous resources

`gfx_ui::resource::AsyncResource<T>` coordinates one asynchronous data source and its reactive
UI state. Keep it in application or document state; clones share the same request owner. Network
clients, request arguments, authentication, caching policy and domain errors remain application
concerns. This fixes repeated loading/error/retry/cancellation bookkeeping at the application
message boundary. It is a permanent core API, with no component-specific task registry or polling
loop. The declarative document resource runtime remains a separate system.

## Loading and the message boundary

```rust
use gfx_ui::resource::{AsyncResource, ResourceCompletion, ResourceState};

// Retain the resource and selector in the application's model/component fields.
let quote = AsyncResource::<Quote>::new();
let label = quote.select(|state| state.value().map_or_else(
    || "No quote".to_owned(),
    |quote| format!("{}: {}", quote.symbol, quote.price),
));
self.value.text(&label);

// In an event/command callback. Clone owned request inputs into each future.
quote.load(ctx.async_executor(), move |cancellation| {
    let client = client.clone();
    async move { client.fetch_quote("TILE", cancellation).await }
})?;

// Register before any load. Deliveries run on the UI thread.
AppRunner::new(app)
    .on_message(|completion: ResourceCompletion<Quote>, app, _| {
        app.quote.apply(completion);
        Ok(())
    })
    .run(())?;
```

The loader factory runs on the UI thread and need not be `Send`; the returned future must be
`Send + 'static`. Output must be `Send + Sync + 'static`, matching the existing typed message bus.
Output need not implement `Clone`: successful values and errors become UI-owned `Rc` handles.
Background tasks carry owner/request identities and plain completion data, never the UI resource
handle. They cannot mutate a widget or keep a destroyed request owner alive.

Register `ResourceCompletion<T>` with `AppRunner::on_message` once for each output type. If several
resources share `T`, use `completion.belongs_to(&resource)` to choose the destination before
consuming the completion with `apply`. A completion for another owner or an obsolete request is
ignored without publishing a state change. If a window may be closed/replaced, route through its
current `get_widget_mut()` as shown in the standalone example; a new resource rejects the old
window's completion even when its output type matches.

## State and operations

| State | Data available through `value()` | Meaning |
|-------|---------------------------------|---------|
| `Idle` | None | No request or successful value |
| `Loading { previous }` | Last success, if any | Current request is pending |
| `Ready(value)` | Current success | No pending request |
| `Failed { error, previous }` | Last success, if any | Current request failed |

`snapshot()` returns an inexpensive owned snapshot. `select`, `select_cell`, and `watch` expose
ordinary reactive bindings and obey explicit `var::batch` notification coalescing. Selection
closures must be pure, as with other derived state. Retain their handles for the binding lifetime.

- `load(executor, factory)` replaces/cancels the previous request and retains the factory for later
  refresh/retry. Loading and failure preserve the last successful value. Missing completion
  registration or an already-cancelled executor returns `Err` without changing state or retry.
- `reload()` calls the retained factory with a fresh request identity and cancellation token. It
  returns `Ok(false)` before the first load or after `clear`, and can retry failure or refresh data.
- `cancel()` cancels only the current request. It returns false when none is active. With previous
  data it settles to Ready, otherwise Idle; it preserves the retry factory.
- `clear()` cancels, forgets data/error/factory, and publishes Idle.
- `apply(completion)` returns whether the exact current request accepted the completion. An
  already-queued success cannot override cancellation of its executor scope.

Factory panics and future-poll panics become Failed state under unwind builds. Panics configured
to abort still abort; destructors and observers follow ordinary Rust/framework panic behavior.
Loading observers may synchronously cancel, clear or replace a request. An obsolete factory is
skipped; a factory that replaces its own request cannot spawn an obsolete future. No internal
resource borrow spans an application callback or a retained factory destructor.

## Ownership and cancellation

Each request uses a child of the supplied executor's cancellation token. Executor clones share
that scope. `EventCtx::async_executor()` and an open `Window::async_executor()` supply the current
window's scope: close, direct destruction or failed initialization cancels it, even if application
code keeps the resource handle alive. Reopening creates a fresh scope. `AppRunner::on_message`
receives the application executor; use that deliberately for data that should outlive an individual
window, or select the open window's executor for window-local data. See
[window task scopes](window-task-scopes.md). A retained resource's retry still refers to its old
executor after close; call `load` with the new open window's executor before reusing it there.
Dropping the last strong `AsyncResource` handle cancels the active request. Keeping only a selector,
snapshot or queued completion does not retain that owner. Such detached snapshots/selections can
still show their last observed state, but receive no further owner updates. Avoid capturing a
resource strongly inside its own retained factory; pass owned request inputs instead to prevent
an application-created reference cycle.

Cancellation drops the asynchronous future before sending its cancellation completion. It cannot
forcibly stop a blocking closure already executing in `spawn_blocking`; blocking work must check
the supplied token. As with all tasks, the supplied runtime must remain alive while work is active.
Result processing remains event-driven through the existing message bus, with one task per load.

## Native example and verification

```sh
cargo run --release -p gfx_components --features metal --example async_resource
GFX_UI_AUTOMATION_TEST=1 cargo run --release -p gfx_components --features metal --example async_resource
RAYON_NUM_THREADS=1 TOKIO_WORKER_THREADS=1 cargo test --release -p gfx_ui --features metal resource::tests -- --test-threads=1
```

The example has real buttons and reactive status/value labels. Automation covers loading, failure
with retained data, retry, cancellation, replacement with an older pending request, and clearing.
Focused semantic tests additionally cover non-Clone output, stale/wrong owners, missing message
registration, scope-cancellation races, last-owner destruction, reentrant observers/factories,
panics and explicit notification batches. Scope cancellation versus an already-queued successful
refresh has a regression test: inspecting the live token before retiring the active request fixes
the race at acceptance, rather than relying only on the background task's cancellation select.
