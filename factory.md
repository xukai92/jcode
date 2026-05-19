# Factory Configuration

## Goal

Evolve jcode — a blazing-fast TUI coding agent with multi-model support, swarm coordination, and 30+ tools — by improving code quality, test coverage, observability, and expanding capabilities.

## Scope

### Modifiable

- src/**/*.rs
- crates/**/*.rs

### Read-only

- Cargo.toml
- Cargo.lock
- README.md
- .github/**

## Guards

- Do not delete or overwrite existing tests
- Do not modify files outside the declared scope
- Do not introduce secrets or credentials into the repository

## Eval

### Command

```bash
python eval/score.py
```

### Threshold

0.55

## Target Branch

master

## Smoke Test

```bash
python eval/score.py > /dev/null 2>&1
```

## Constraints

- Prefer small, incremental changes over large rewrites
- Each change should be accompanied by at least one test
- Follow the existing code style and conventions
- This is a Rust project — cargo is not available in the eval environment, so evals use static analysis
