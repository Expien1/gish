# AGENTS.md

## Development Principles

- Before changing anything, read the relevant code and docs, restate the requirement, and assess feasibility, difficulty, regression risk, and conflicts with the existing design.
- For non-trivial work, first write a detailed `todo.md` plan (approach, execution details, caveats); never commit it, delete each item as it is completed, and remove the file when all tasks are done.
- Work in small, independently reviewable and reversible steps, committing to git after each step once the full test suite passes.
- Maintain documentation in English during development; translate the Chinese docs as a one-shot mirror only when preparing a new release.
- Before every commit, check whether the change affects documented behavior and sync the English docs accordingly.
- Place config keys and CLI flags where their semantics belong (`[runtime]` for runtime behavior), use tri-state CLI overrides in both directions, and treat contradictory pairs as usage errors.
- Keep concerns decoupled: output format only selects stdout serialization and never affects write-back; persistence is controlled solely by `save_context` / `--save` / `--no-save`.
- Test at unit, CLI, and local mock-e2e layers without real API calls, assert key invariants (byte-identical context lines, untouched files), and verify with `cargo test`, `cargo build` (zero warnings), and `cargo fmt --check`.
- Respect hard project constraints (dependency allowlist, single binary, stdout/stderr separation, previews reusing the real request builder) and record known caveats in docs and `CHANGELOG.md`.
