#!/usr/bin/env python3
"""Eval script for the Software Factory — static analysis for Rust projects.

Runs each eval dimension via file-system analysis (no cargo required)
and outputs JSON to stdout.

Output format:
    {"results": [{"name": str, "score": float, "weight": float, "passed": bool, "details": str}, ...]}
"""

import json
import re
import sys
from pathlib import Path

SKIP_DIRS = {"target", ".git", ".factory", "eval", "node_modules"}

def _rs_sources() -> list[Path]:
    return [
        f for f in Path(".").rglob("*.rs")
        if not any(p in f.parts for p in SKIP_DIRS)
    ]


def eval_tests() -> dict:
    """Count test infrastructure in .rs files."""
    sources = _rs_sources()
    if not sources:
        return {"name": "tests", "score": 0.0, "weight": 0.5555555555555556,
                "passed": False, "details": "No .rs files found"}

    test_count = 0
    test_file_count = 0
    source_file_count = len(sources)

    for src in sources:
        if src.name.endswith("_tests.rs"):
            test_file_count += 1
        try:
            code = src.read_text(errors="replace")
        except OSError:
            continue
        for line in code.splitlines():
            if "#[test]" in line or "#[cfg(test)]" in line:
                test_count += 1

    score = round(min(1.0, test_count / max(source_file_count * 0.5, 1)), 3)

    details = (
        f"test_annotations={test_count}, test_files={test_file_count}, "
        f"source_files={source_file_count}"
    )
    return {"name": "tests", "score": score, "weight": 0.5555555555555556,
            "passed": score >= 0.3, "details": details}


def eval_lint() -> dict:
    """Static analysis of .rs code quality."""
    sources = _rs_sources()
    if not sources:
        return {"name": "lint", "score": 1.0, "weight": 0.3333333333333333,
                "passed": True, "details": "No .rs files found"}

    unwrap_count = 0
    unsafe_count = 0

    for src in sources:
        try:
            code = src.read_text(errors="replace")
        except OSError:
            continue
        unwrap_count += len(re.findall(r"\.unwrap\(\)", code))
        unsafe_count += len(re.findall(r"\bunsafe\b", code))

    source_file_count = len(sources)
    unwrap_per_file = unwrap_count / max(source_file_count, 1)
    unsafe_per_file = unsafe_count / max(source_file_count, 1)
    score = round(max(0.0, 1.0 - (unwrap_per_file * 0.15 + unsafe_per_file * 0.3)), 3)

    details = f"unwrap={unwrap_count}, unsafe={unsafe_count}, source_files={source_file_count}"
    return {"name": "lint", "score": score, "weight": 0.3333333333333333,
            "passed": score >= 0.5, "details": details}


def eval_observability() -> dict:
    """Analyze .rs files for logging/tracing instrumentation."""
    sources = _rs_sources()
    if not sources:
        return {"name": "observability", "score": 0.0, "weight": 0.11111111111111112,
                "passed": True, "details": "No .rs source files found"}

    tracing_pat = re.compile(
        r"\b(info!|warn!|error!|debug!|trace!)"
        r"|tracing::"
        r"|#\[instrument"
        r"|logging::(info|error|warn|debug|tool_call|crash)"
        r"|crate::logging"
        r"|eprintln!"
    )

    total_rs_files = len(sources)
    files_with_logging = 0
    trace_calls = 0
    has_tracing_crate = False

    for src in sources:
        try:
            code = src.read_text(errors="replace")
        except OSError:
            continue
        file_hits = 0
        for line in code.splitlines():
            if tracing_pat.search(line):
                file_hits += 1
        if file_hits:
            files_with_logging += 1
        trace_calls += file_hits
        if ("tracing::" in code or "#[instrument" in code
                or "use crate::logging" in code or "mod logging" in code
                or "crate::logging::" in code):
            has_tracing_crate = True

    score = min(1.0,
        0.4 * (files_with_logging / total_rs_files)
        + 0.3 * float(has_tracing_crate)
        + 0.3 * min(1.0, trace_calls / max(total_rs_files, 1))
    )
    score = round(score, 3)

    details = (
        f"files_with_logging={files_with_logging}/{total_rs_files}, "
        f"trace_calls={trace_calls}, "
        f"has_tracing_crate={'yes' if has_tracing_crate else 'no'}"
    )
    return {"name": "observability", "score": score, "weight": 0.11111111111111112,
            "passed": score >= 0.3, "details": details}


EVALS = [eval_tests, eval_lint, eval_observability]


def main() -> None:
    results = [fn() for fn in EVALS]
    output = {"results": results}
    json.dump(output, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
