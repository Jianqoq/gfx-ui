# Independent window layout roots

## Contract and reason

A window-painted native Portal normally retains attached layout. That is useful for native
overlays, but does not model a browser Portal physically mounted at document.body: CSS hiding
the logical owner would otherwise zero the floating content, and percentages resolve against
the wrong containing block. BuildContext::set_window_layout_root(surface, true) opts the actual
surface into an independent viewport layout. It is a layout root-cause seam, not a component
size compensation, a reparenting shim or a Taffy fork.

The authoritative Taffy tree remains the logical ownership tree. parent(), ancestors(), authored
children, keyboard/event ancestry, candidate membership and retirement keep their existing
semantics. Independent surfaces are removed only from the official layout algorithm's physical
child traversal. The existing native adapter runs official Taffy algorithms for the main tree
and each registered descendant root, with the same supplied viewport available space and
measurement closure. Nested registered roots are independent too. Unrelated/detached trees are
not computed by another root's frame.

Own CSS display:none still hides a surface. Native visible(false) and inherited native visibility
still control it, preserving popup open/closed and component-owner lifetime behavior.
Disabling registration restores ordinary flow without replacing a node or resetting its styles.
Node retirement/candidate rollback retires registration; stale/foreign-window/candidate-invalid
widgets are rejected before mutation.

## Projection and cache ownership

Only direct parents of registered roots retain a projected child list. It preserves native
placement order while excluding physical roots. Topology and visual-order changes invalidate
this sparse projection; unchanged frames do not rescan logical ancestry, allocate sibling lists,
or invalidate measurements. Active registered descendants are cached for the requested main root.
Taffy's retained logical ancestry continues invalidating appropriate caches on styles or structure
changes. Switching to the existing native layout adapter clears stock-runner caches once so
cached geometry cannot refer to the wrong result store. Trees which have never enabled containment or physical roots
retain the stock runner and allocate no projected child lists. Once selected, the native adapter
retains its geometry store across later toggles, preserving cache ownership.

The projection does not add another ownership graph. In particular, no separate logical-parent
table, viewport wrapper node, tree detachment or alternate layout algorithm is involved.
Candidate commits and rollback continue using the existing logical topology transaction.

## Matching scene coordinates

A registered surface also begins an independent native scene domain. Its parent layout origin,
ancestor affine/collapse, ancestor viewport clips and ancestor Motion projection are reset before
its own transforms are applied. A per-traversal native-root marker prevents aliases and Motion
from entering the same boundary twice: the surface's own Motion/view transform must survive.
Nested registered roots start independent domains. Monitor DPI is unchanged.

Generated composites enter this domain both before their own native root and before presenting
externally declared root children. Native primitive scene synchronization, Motion and dynamic
hosts use the same protocol. Custom manual scene adapters call SceneCtx::layout_child_ctx before
applying their own presentation. Ordinary child contexts keep attached semantics; generic
#[portal] still opts only into front-layer painting and clip escape by default.

The root's own collapsed transform remains collapsed. Crossing a logical ancestor's scale(0)
does not require inverting a singular matrix or substituting an epsilon scale. Presentation,
pointer bounds and semantic bounds consume the same resulting native geometry. Event hit paths
and native visibility remain logical. Native semantic grouping is still the native ownership
model; this change does not claim arbitrary browser physical-DOM accessibility ancestry.
