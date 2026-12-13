"""CLI tool to import any user pet photo/illustration into a LayPaw 2.5D pet pack."""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from tools.pet_pipeline.layer_builder import build_pet_pack


def _slugify(name: str) -> str:
    ascii_part = re.sub(r"[^a-zA-Z0-9_-]+", "_", name).strip("_").lower()
    if ascii_part:
        return ascii_part[:32]
    # Deterministic fallback id for non-ASCII names
    import hashlib
    return "pet_" + hashlib.sha1(name.encode("utf-8")).hexdigest()[:8]


def main() -> int:
    parser = argparse.ArgumentParser(description="Import pet photo/illustration into LayPaw 2.5D pack")
    parser.add_argument("--image", type=Path, required=True, help="Primary Idle image path (PNG/JPG/WEBP/BMP)")
    parser.add_argument("--pet-image", type=Path, default=None, help="Optional aligned Pet/Happy expression image")
    parser.add_argument("--letter-image", type=Path, default=None, help="Optional aligned Letter pose image")
    parser.add_argument("--name", type=str, default=None, help="Display name for menu")
    parser.add_argument("--pet-id", type=str, default=None, help="Folder id under out-root")
    parser.add_argument(
        "--out-root",
        type=Path,
        default=ROOT / "build" / "laypaw_win" / "assets" / "pets",
        help="Root directory holding pet packs",
    )
    parser.add_argument("--override", type=Path, default=None, help="Optional overrides JSON path")
    args = parser.parse_args()

    try:
        display_name = args.name or args.image.stem
        pet_id = args.pet_id or _slugify(display_name)
        overrides = None
        if args.override is not None:
            overrides = json.loads(args.override.read_text(encoding="utf-8"))

        out_dir = args.out_root / pet_id
        res = build_pet_pack(
            idle_path=args.image,
            out_dir=out_dir,
            pet_id=pet_id,
            display_name=display_name,
            pet_path=args.pet_image,
            letter_path=args.letter_image,
            overrides=overrides,
        )
        print(json.dumps(res, ensure_ascii=False))
        return 0
    except Exception as exc:
        print(json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False))
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
