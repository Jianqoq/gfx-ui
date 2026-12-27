# Component dependency and SDK integration

The component library uses gfx_ui and its macros from the same Git revision.
The initial snapshot of this repository included only part of the SDK that the
component library used. Changing the dependency URL alone left unresolved
imports across both Windows backends. The fix restores the native implementations,
their public exports and the corresponding tests on top of the current code.

- Text and SVG styles inherit across authored scopes. Selection, wrapping and
  inline objects use the [prepared text geometry](prepared-text-flow.md).
- Pointer source, touch sequences, focus, keyboard activation, scroll navigation
  and accessible names come from the same native scene as hit testing. An
  already focused control keeps its keyboard focus indication on a same-owner
  pointer press. Enter repeats require an explicit control policy.
- [Window layout roots](window-layout-roots.md) and positioned overflow clips
  must agree across painting and pointer routing. The shared leaf predicate
  checks the point against the positioning clips.
- [Style transitions](style-transitions.md) use gfx_motion. The SDK registers
  optical faces only when the caller supplies them. The inspector continues
  to use system fonts.

Check both Git revisions before updating a component pin. Compare the local
branch with the remote branch and inspect uncommitted changes separately.
Build the component crate using its locked Git dependency and verify that a
source install selects the same revision. No checkout of an archived repository
or filesystem dependency override should be required for consumers.
