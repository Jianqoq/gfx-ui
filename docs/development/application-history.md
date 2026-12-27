# Application-owned undo and redo

`gfx_ui::history::History` owns a bounded sequence of reversible application diffs. This is the
application's history authority, rather than an automatically recorded stream of arbitrary state
writes. Keep one handle per document or editing scope. Clones share that history.

```rust
use gfx_ui::{history::{Edit, History, MergeKey}, var::StateCell};
let history = History::new(100);
let value = StateCell::new(0);
let (undo, redo) = (value.clone(), value.clone());
history.execute(Edit::new("Increment",
    move || { undo.set(undo.get_val() - 1); Ok(()) },
    move || { redo.set(redo.get_val() + 1); Ok(()) },
))?;
history.undo()?;
history.redo()?;
```

Use `execute` to apply redo and retain a new edit. Use `record` when a gesture has already applied
its changes; recording calls neither callback. `undo` / `redo` return `Ok(false)` on an empty stack.
An empty group does nothing and preserves redo. Capacity zero applies edits but retains none.
New edits discard the redo branch; exceeding capacity evicts the oldest undo entry. Capacity bounds
entries, not captured byte size or the number of incremental diffs in a long gesture.

`Edit::group(label, edits)` flattens nested groups into one entry. Redo follows declaration order;
undo follows reverse order. Create one `MergeKey::new()` at gesture start and apply
`.merge_key(&key)` to each recorded sample. Adjacent entries with the same key combine until any
undo/redo attempt ends the merge window. A new gesture needs a new key. Merging retains **every**
incremental diff; keeping only the first undo and last redo would lose intermediate changes.

## Error and ownership contract

Each callback must be atomic on `Err`: validate before mutating application data. If a group fails,
History attempts the opposite operation on every completed diff, in reverse completion order.
Successful recovery preserves the originating stack and allows a retry. Incomplete rollback or a
callback panic poisons the history and disables playback. Reconcile application data, then call
`clear`; clearing discards entries and does not restore application data. A panic resumes after
metadata and stack ownership have been repaired. A failed playback retains its entry; a failed
new execution is not recorded. History cannot reverse irreversible external side effects.

No history borrow is held across application callbacks or captured-value destructors. Mutation
reentry returns `HistoryError::Busy`. Use `is_busy()` in model observers to avoid recording playback
as a new edit. History remains busy while publishing its deferred notifications, including when
operations join an enclosing `var::batch`. Subsequent authored operations in that enclosing body
are allowed; observer feedback during its flush is rejected. A scheduler-owned marker resets even
on unwind. Empty operations retain no publication marker, so unrelated observers in an enclosing
batch can still record their own edits. This addresses notification ownership at the actual boundary, rather than relying on
a scoped guard that expires before an outer batch flushes.

`status()` is an observation/binding source with undo/redo depths, labels and poison state; treat it
as read-only. Source data, metadata, command labels and enabled states publish in one batch.
`downgrade()` provides a `WeakHistory` for callbacks stored by the same history or its data model;
use it to avoid strong ownership cycles.

## Commands and native example

`undo_command()` and `redo_command()` produce `edit.undo` and `edit.redo` commands with live
availability and labels. Add localized/platform shortcuts and register on the document's root.
`ButtonModel::from_command` and ActionMenu consume those same commands. Existing nearest-enabled
focus routing applies, so an Input with a local enabled undo/redo action takes precedence; a
Button bound directly to the application command invokes that document action after focus moves.
Input retains its existing text-and-selection history, IME behavior and capacity.

```sh
cargo run --release -p gfx_components --features metal --example history
GFX_UI_AUTOMATION_TEST=1 cargo run --release -p gfx_components --features metal --example history
```

The example exercises application buttons, primary undo shortcut, branch invalidation, and text
undo/redo in the same window. Semantic tests cover bounds, groups, incremental merging, error
rollback, rollback failures, panics, nested batches, command metadata, reentry and capture cleanup.
