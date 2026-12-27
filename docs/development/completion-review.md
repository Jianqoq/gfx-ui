# Completion Review

This review loop is mandatory after every feature or bug fix.

## Completion Review (required)

After implementing a change, follow this loop before considering the work done.

### Step 1 — Correctness

Ask yourself:

- Is the logic clear?
- Are the semantics correct?
- Are there logic bugs or edge cases missed?

If anything is wrong or unclear, fix the code and **return to Step 1**.

### Step 2 — Structure and quality

Step back and review the change as a whole:

| Question | If no → action |
|----------|----------------|
| Is the code well organized? | Reorganize modules, split files, align helpers |
| Is it readable? | Rename, simplify, remove indirection |
| Is it extensible? | Fix APIs, reduce coupling, avoid one-off hacks |
| Is it maintainable? | Align similar components, deduplicate, document non-obvious choices |

If any answer is unsatisfactory, reorganize the code and **return to Step 1**.

### Step 3 — Bug fixes: tests and comments

When fixing a bug:

- Add a **regression test** that fails without the fix and passes with it.
- Add a **comment** (only where non-obvious) explaining **why** the change was made and whether it fixes the root cause or is a temporary workaround.

New features also need semantic tests and edge-case coverage.

### Step 4 — Verify no regression

Run tests and lint on affected crates:

```bash
cargo test --release -p <affected_crate>
cargo fmt
cargo clippy --release -p <affected_crate>
```

If tests fail or a new gap is found, fix it and **return to Step 1**.

For releases and changes to dependencies, copied code, fonts or bundled assets, follow
the [license checks](../../third_party_licenses/README.md). Verify the notices against
the files distributed with each product.

Only stop when Steps 1–4 pass without further changes.
