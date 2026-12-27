# gfx_ui Development Guide

This is the entry point for internal gfx_ui engineering documentation. It applies to `gfx_ui`
and its built-in Devtools; it is not the end-user API reference.

Read the documents relevant to the code being changed:

- [Architecture and rendering](docs/development/architecture.md) — crate boundaries, frame
  transactions, and retained rendering.
- [macOS windows and native Metal](docs/development/macos-metal.md) — AppKit event pumping,
  Metal resource ownership, Retina size APIs and validation commands.
- [DX12 presentation](docs/development/dx12-presentation.md) — composition, pixel mapping,
  exposed-area background, frame ownership and actual-desktop regression checks.
- [Components and code organization](docs/development/components.md) — widget lifecycle,
  `ElementSetup`, public component design, and module structure.
- [State, theme, layout, overlays, and portals](docs/development/state-layout-theme.md) — reactive
  bindings, layout invalidation, responsive geometry, and transient-surface placement.
- [Prepared text flow](docs/development/prepared-text-flow.md) covers shaping, wrapping, inline objects, selection and optical fonts.
- [Motion](docs/development/motion.md) — independent animation core, native bindings, shared
  frame scheduling, interruption, wrapper geometry, and migration boundaries.
- [Interaction, automation, and accessibility](docs/development/interaction-automation.md) —
  input semantics, native platform boundaries, `UiAutomation`, and accessibility adapters.
- [Application history](docs/development/application-history.md) — document undo/redo, operation
  groups, gesture merging, and scoped commands.
- [Window task scopes](docs/development/window-task-scopes.md) — per-open cancellation, task
  replacement/restart, callback routing, and window teardown.
- [Asynchronous resources](docs/development/async-resources.md) — application-owned loading,
  retained data, retry, cancellation, and typed message delivery.
- [Debugging and performance](docs/development/debugging-performance.md) — widget tracing,
  failure diagnosis, profiling, and semantic validation.
- [Completion Review](docs/development/completion-review.md) — mandatory correctness, structure,
  regression-test, formatting, test, and lint loop.


When a change introduces or alters an architectural invariant, update the relevant development
document in the same change.
