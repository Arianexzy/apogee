## Code style

- Functions: generally should be under 20 lines.
- Files: generally under 500 lines. Split by responsibility.
- One thing per function, one responsibility per module (SRP).
- Names: specific and unique. Avoid `data`, `handler`, `Manager`. Prefer names that return <5 grep hits in the codebase.
- Types: explicit. Explicit types at API boundaries. No untyped public APIs.
- No code duplication. Extract shared logic into a function/module.
- Early returns over nested if's. Max 2 levels of indentation.
- Exception messages must include the offending value and expected shape.

## Comments

- Keep your own comments. Don't strip them on refactor — they carry intent and provenance.
- Write WHY, not WHAT. Skip `// increment counter` above `i++`.
- Docstrings on public functions: intent + one usage example.
- Reference issue numbers / commit SHAs when a line exists because of a specific bug or upstream constraint.

## Tests

- Tests run with a single command: `cargo test`.
- Every new function gets a test. Bug fixes get a regression test.
- Mock external I/O (API, DB, filesystem) with named fake classes, not inline stubs.
- Tests must be F.I.R.S.T: fast, independent, repeatable, self-validating, timely.

## Dependencies

- Inject dependencies through constructor/parameter, not global/import.
- Wrap third-party libs behind a thin interface owned by this project.

## Structure

- Follow the project's existing layout.
- Prefer small focused modules over god files.
- Predictable paths: src/lib.rs, src/bin/, tests/

## Formatting

- Use the language default formatter (`cargo fmt`). Don't discuss style beyond that.

## Logging

- Structured JSON when logging for debugging / observability.
- Plain text only for user-facing CLI output.

## Anti-Complexity Constraints

Before adding abstraction, first look for the simplest implementation
that satisfies the requirement.

Do not introduce:
- new layers
- interfaces
- services
- factories
- event systems
- caching
- dependencies
- generalized frameworks

unless there is a demonstrated need.

Prefer deleting code over adding abstraction.

After implementation, inspect the diff specifically for:
- unnecessary abstractions
- speculative generalization
- duplicated logic
- excessive indirection
- code that could be simpler
