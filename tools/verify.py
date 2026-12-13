"""Workspace verification entrypoint: Python syntax, pet pipeline tests, and locked Rust tests."""

from __future__ import annotations

import ast
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def check_python_syntax() -> None:
    count = 0
    for path in sorted((ROOT / "tools").rglob("*.py")):
        ast.parse(path.read_text(encoding="utf-8"), str(path))
        count += 1
    print(f"OK  python syntax checked ({count} files under tools/)")


def run_step(cmd: list[str], label: str) -> None:
    proc = subprocess.run(cmd, cwd=ROOT, check=False)
    if proc.returncode != 0:
        raise RuntimeError(f"{label} failed with exit code {proc.returncode}")


def main() -> int:
    check_python_syntax()
    run_step(
        [sys.executable, "-B", "-X", "utf8", str(ROOT / "tools" / "pet_pipeline" / "test_pipeline.py")],
        "pet_pipeline tests",
    )
    run_step(
        ["cargo", "test", "--locked", "--manifest-path", "apps/laypaw_win/Cargo.toml"],
        "cargo test --locked",
    )
    print("VERIFY_OK  clean Step-1 checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
