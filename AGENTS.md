# AGENTS.md

## Build and test

- Run tests in release mode

## Git history

- Preserve existing commits. Append new commits and use normal pushes.
- If branches diverge, preserve both histories with a merge. Only rewrite history when the user
  explicitly requests it.

## Development documentation

- Start with `UI_DEV.md`, then read the relevant documents under `docs/development/` before
  changing architecture, components, state/layout, interaction, automation, accessibility,
  rendering, debugging, or performance behavior.
- Treat the documented invariants as implementation requirements, not optional guidance.
- Update the relevant development document when a change adds or alters an invariant.

## Engineering rules

- Route animation execution through the independent `gfx_motion` crate; keep native property,
  input and lifetime binding in `gfx_ui`. Do not add another timeline/sampler. See
  `docs/development/motion.md`.
- Don't write code only to let tests pass, implement correct semantics and correct algorithms.
- Do not optimize for minimal patches if the current structure is wrong.
- Large refactors are acceptable when they improve correctness.
- Do not add fixture-specific hacks.
- Keep code concise: if one line is clearer than two, use one line.
- Prefer simple, direct, high-performance code.
- Avoid redundant code, unnecessary abstractions, repeated work, and unused paths.
- If unused or unnecessary code is discovered while working, remove or simplify it.
- Do not keep compatibility shims unless they preserve required semantics.
- Every time you finish a change, check whether the code is organized, maintainable, and readable;
  refactor when needed.
- For every bug fix or new feature, document why the change exists and whether it fixes the root
  cause or is a temporary workaround.
- Do not optimize for minimal or backward-compatible patches when the current structure is wrong;
  design for long-term maintainability, readability, organization, and clear control flow.
- Split files that contain too many independent responsibilities.

## Crate

- General UI components belong to `gfx_ui_shadcn`. The retired `gfx_components` crate must not
  be restored. Devtools ships inside `gfx_ui`; its support widgets are private implementation details.

## Testing policy

- Every bug fix must include a regression test.
- Every new feature must include semantic tests and edge cases.
- If a suspected bug is found while coding, add a focused test first, then fix it.
- Temporary diagnostic tests are allowed but must be removed before finishing unless they become permanent regression tests.

## Completion policy

After each feature or bug fix, follow
[`docs/development/completion-review.md`](docs/development/completion-review.md):

1. **Correctness** — logic clear, semantics correct, no bugs; fix and repeat if not.
2. **Structure** — organization, readability, extensibility, maintainability; reorganize and return to step 1 if lacking.
3. **Bug fixes** — regression test + comment explaining why (root cause vs workaround).
4. **Verify** — `cargo test --release` on affected crates, then `cargo fmt` and `cargo clippy --release`; return to step 1 on failure.

Update docs/agent instructions when the change impacts them.

## Important

Keep reviewing changes until the code is well organized, clear, maintainable, free of redundant
paths, and no bugs remain. Add regression tests for every bug found before declaring the work
complete.
