# Use imperative hosts for dynamic widget mounting

`gfx_ui` supports runtime-heterogeneous component trees through imperative `DynSlot` and
`DynChildren` hosts while retaining the existing statically dispatched component path. We chose
explicit mutations over React-style declarative reconciliation so applications control when a
component is mounted, moved, replaced, or removed without rerunning render functions or diffing a
virtual tree.

## Considered Options

- A public React-style reconciler was rejected because implicit key/type matching and repeated tree
  diffing conflict with gfx_ui's retained widget instances and explicit frame transactions.
- A public raw widget vtable was rejected because `Box<dyn Widget>` would expose framework traversal
  and lifecycle details that applications must not implement or bypass. Public mounting remains
  generic over concrete widget types and crosses a sealed internal adapter.

## Consequences

`DynSlot` owns one optional child and `DynChildren` owns an ordered collection. Each mounted
lifetime has a host-local `DynChildId`; explicit mutations use that identity rather than a current
index and return a `DynMutationTicket` when completion is deferred to the UI-thread mutation phase.
A dynamic host handle may submit an atomic mutation batch, which becomes visible completely or not
at all. Factories and setup closures queued for that phase are owned, typed, and `'static`;
borrowed `WidgetInit::Args` are not queueable.

Batch atomicity is scoped to one host. Submitting to a nested dynamic host while its parent
candidate is being prepared creates a separate deferred transaction; it is not recursively folded
into the parent batch. Fixed subtree internals should remain statically owned when they must first
appear atomically, with dynamic hosts placed at the boundaries whose child identity or concrete type
actually changes at runtime.

Atomic preparation covers only the unpublished candidate subtree and framework resources owned by
its candidate Element IDs. A factory/setup closure may configure that candidate, but must not use a
captured committed widget, an unrelated Element ID, shared application or native state, the global
keymap, I/O, or another external effect. Low-level `BuildContext` access outside candidate ownership
is an explicit non-rollback escape hatch, not part of the transaction contract. Publish external
effects only after the ticket reports `Committed`; rejection guarantees the old host topology and
candidate-owned framework stores, not side effects produced by a closure that violates this rule.

Each host owns a real Element/Taffy root, and every mounted concrete `Widget::root()` is its direct
layout child. The internal adapter adds no layout or semantic wrapper, applies the complete ordinary
widget lifecycle on the UI thread, and keeps a sparse ordered index of portal-capable children with
a constant-time empty-portal exit. The statically dispatched path remains supported alongside
imperative dynamic hosts.
