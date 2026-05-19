# Builder Agent Output

- **timestamp:** 2026-05-19T18:48:27Z
- **exit_code:** 0

---

Committed. Both issues are fixed in `eval/score.py`:

1. **eval_lint**: Scoring now normalizes per source file (`unwrap_per_file * 0.15 + unsafe_per_file * 0.3`), giving 0.778 instead of 0.0 for 964 unwraps across 773 files.
2. **eval_observability**: Pattern now matches `logging::info`, `crate::logging`, `eprintln!`, etc., and `has_tracing_crate` detects `use crate::logging` / `mod logging` / `crate::logging::`. Score went from near-zero to 0.695.
