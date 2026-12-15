"""Idempotent Google Drive sync utility for LayPaw cats_v1 assets and model weights."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import time
import zipfile


ROOT = Path(__file__).resolve().parents[2]
FOLDER_MIME = "application/vnd.google-apps.folder"
DRIVE_ROOT_NAME = "LayPaw-Assets"
_RATE_LIMIT_DELAYS = (5, 15, 30)


def _gdrive_bin() -> str:
    found = shutil.which("gdrive")
    if found:
        return found
    raise RuntimeError("gdrive CLI not found on PATH")


def _run_gdrive(args: list[str], expect_json: bool = True) -> object:
    cmd = [_gdrive_bin()]
    if expect_json:
        cmd.append("--json")
    cmd.extend(args)
    for attempt in range(len(_RATE_LIMIT_DELAYS) + 1):
        time.sleep(0.3)
        try:
            proc = subprocess.run(
                cmd,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                encoding="utf-8",
                timeout=180,
                check=False,
            )
            if proc.returncode == 0:
                out = proc.stdout.strip()
                if not expect_json:
                    return out
                if not out:
                    return []
                return json.loads(out)
            err = (proc.stderr or proc.stdout or "").strip()
            is_transient = any(
                token in err
                for token in (
                    "RATE_LIMIT_EXCEEDED",
                    "rateLimitExceeded",
                    "Quota exceeded",
                    "Error 429",
                    "response code 500",
                    "response code 502",
                    "response code 503",
                    "wsarecv",
                    "forcibly closed",
                    "connection reset",
                    "unexpected EOF",
                )
            )
        except subprocess.TimeoutExpired:
            err = "gdrive command timed out (180s)"
            is_transient = True
        if is_transient and attempt < len(_RATE_LIMIT_DELAYS):
            wait_s = _RATE_LIMIT_DELAYS[attempt]
            print(f"RETRY  transient error on {' '.join(args[:2])}: {err[:120]}, waiting {wait_s}s...", flush=True)
            time.sleep(wait_s)
            continue
        raise RuntimeError(f"gdrive command failed ({' '.join(args)}): {err}")
    raise RuntimeError(f"gdrive command exhausted retries ({' '.join(args)})")


def list_children(parent_id: str | None) -> list[dict]:
    args = ["readonly", "ls"]
    if parent_id:
        args.append(parent_id)
    args.extend(["--max", "200"])
    res = _run_gdrive(args, expect_json=True)
    return res if isinstance(res, list) else []


def ensure_folder(name: str, parent_id: str | None = None) -> str:
    for item in list_children(parent_id):
        if item.get("name") == name and item.get("mimeType") == FOLDER_MIME:
            return str(item["id"])
    args = ["mutate", "mkdir", name]
    if parent_id:
        args.extend(["--parent", parent_id])
    _run_gdrive(args, expect_json=False)
    for item in list_children(parent_id):
        if item.get("name") == name and item.get("mimeType") == FOLDER_MIME:
            return str(item["id"])
    raise RuntimeError(f"Failed to resolve created Drive folder: {name}")


def ensure_path(rel_parts: list[str], root_id: str | None = None) -> str:
    cur = root_id
    for part in rel_parts:
        if part:
            cur = ensure_folder(part, cur)
    assert cur is not None
    return cur


def upload_or_update(local_path: Path, parent_id: str, children_cache: dict[str, dict] | None = None) -> tuple[str, int]:
    """Upload file or update if size differs; returns ('uploaded'|'updated'|'skipped', bytes)."""
    if not local_path.is_file():
        raise FileNotFoundError(f"Missing local file: {local_path}")
    size = local_path.stat().st_size
    if children_cache is None:
        children_cache = {
            str(item["name"]): item
            for item in list_children(parent_id)
            if item.get("mimeType") != FOLDER_MIME
        }
    existing = children_cache.get(local_path.name)
    if existing:
        remote_size = int(existing.get("size") or -1)
        if remote_size == size:
            return "skipped", size
        _run_gdrive(["mutate", "update", str(existing["id"]), str(local_path)], expect_json=False)
        return "updated", size
    _run_gdrive(["mutate", "upload", str(local_path), "--parent", parent_id], expect_json=False)
    return "uploaded", size


def sync_flat_files(files: list[Path], parent_id: str, label: str) -> tuple[int, int, int]:
    """Sync a list of local files into one Drive folder; returns (uploaded, updated, total_bytes)."""
    existing = {
        str(item["name"]): item
        for item in list_children(parent_id)
        if item.get("mimeType") != FOLDER_MIME
    }
    uploaded = 0
    updated = 0
    total_bytes = 0
    kept = [f for f in files if f.exists()]
    for f in kept:
        status, sz = upload_or_update(f, parent_id, existing)
        total_bytes += sz
        if status == "uploaded":
            uploaded += 1
        elif status == "updated":
            updated += 1
    print(f"SYNC  {label}: {len(kept)} files ({total_bytes / (1024 * 1024):.2f} MB), uploaded={uploaded}, updated={updated}")
    return uploaded, updated, total_bytes


def pack_tree_bundle(zip_path: Path, mappings: list[tuple[Path, str]]) -> Path:
    """Pack multiple (local_path, archive_prefix) trees/files into a restore-ready zip bundle."""
    zip_path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
        for src, prefix in mappings:
            if src.is_file():
                arc = f"{prefix}/{src.name}" if prefix else src.name
                zf.write(src, arcname=arc)
            elif src.is_dir():
                for p in sorted(src.rglob("*")):
                    if p.is_file():
                        rel = str(p.relative_to(src)).replace("\\", "/")
                        arc = f"{prefix}/{rel}" if prefix else rel
                        zf.write(p, arcname=arc)
    return zip_path


def sync_stage1() -> None:
    cats_build = ROOT / "build" / "cats_v1"
    bundles_dir = cats_build / "gdrive_bundles"

    assets_root_id = ensure_folder(DRIVE_ROOT_NAME)
    ensure_folder("models", assets_root_id)
    ensure_path(["custom_demo", "my_cat"], assets_root_id)
    cats_v1_id = ensure_folder("cats_v1", assets_root_id)

    stage1_id = ensure_folder("stage1", cats_v1_id)
    round2_id = ensure_folder("stage1_round2", cats_v1_id)
    for placeholder in ("stage2", "stage3_british", "stage4"):
        ensure_folder(placeholder, cats_v1_id)

    r1_bundle = pack_tree_bundle(
        bundles_dir / "cats_v1_stage1_complete.zip",
        [
            (cats_build / "stage1" / "raw", "stage1/raw"),
            (cats_build / "stage1" / "extra_ragdoll", "stage1/extra_ragdoll"),
            (cats_build / "stage1" / "meta.json", "stage1"),
            (cats_build / "review", "review"),
        ],
    )
    r2_bundle = pack_tree_bundle(
        bundles_dir / "cats_v1_stage1_round2_complete.zip",
        [
            (cats_build / "stage1_round2" / "raw", "stage1_round2/raw"),
            (cats_build / "review_round2", "review_round2"),
        ],
    )

    total_bytes = 0
    total_files = 0

    r1_files = [
        cats_build / "review" / "inspect_B.png",
        cats_build / "review" / "inspect_R.png",
        cats_build / "review" / "inspect_O.png",
        r1_bundle,
    ]
    _, _, b = sync_flat_files(r1_files, stage1_id, "cats_v1/stage1")
    total_bytes += b
    total_files += sum(1 for p in r1_files if p.exists())

    r2_files = [
        cats_build / "review_round2" / "inspect_B2.png",
        cats_build / "review_round2" / "inspect_R2.png",
        cats_build / "review_round2" / "inspect_O2.png",
        cats_build / "review_round2" / "british_styles.png",
        r2_bundle,
    ]
    _, _, b = sync_flat_files(r2_files, round2_id, "cats_v1/stage1_round2")
    total_bytes += b
    total_files += sum(1 for p in r2_files if p.exists())

    print(f"GDRIVE_STAGE1_OK  total_files={total_files} total_mb={total_bytes / (1024 * 1024):.2f}")


def _sync_clip_stage(
    stage_dir: Path,
    pet_pack_dir: Path,
    pet_id: str,
    bundle_prefix: str,
    target_id: str,
    drive_label: str,
    bundles_dir: Path,
) -> tuple[int, int]:
    """Pack and sync a Stage 3/4 clip directory and pet pack to a Drive folder."""
    if not stage_dir.is_dir():
        return 0, 0
    files: list[Path] = [
        stage_dir / "raw_contact.png",
        stage_dir / "matted_contact.png",
        stage_dir / "qa_report.json",
        stage_dir / "matte_billing.json",
        stage_dir / "flow_prompts.json",
    ]
    raw_videos_dir = stage_dir / "raw_videos"
    if raw_videos_dir.is_dir():
        raw_items: list[tuple[Path, str]] = [(raw_videos_dir, "raw_videos")]
        extract_meta = stage_dir / "extract_meta.json"
        if extract_meta.is_file():
            raw_items.append((extract_meta, ""))
        files.append(pack_tree_bundle(bundles_dir / f"{bundle_prefix}_raw_videos.zip", raw_items))

    rev_videos_dir = stage_dir / "review_videos"
    if rev_videos_dir.is_dir():
        rev_items: list[tuple[Path, str]] = [(rev_videos_dir, "review_videos")]
        if (stage_dir / "review").is_dir():
            rev_items.append((stage_dir / "review", "review"))
        if (stage_dir / "qa_report.json").is_file():
            rev_items.append((stage_dir / "qa_report.json", ""))
        files.append(pack_tree_bundle(bundles_dir / f"{bundle_prefix}_review_videos.zip", rev_items))

    if pet_pack_dir.is_dir():
        files.append(
            pack_tree_bundle(
                bundles_dir / f"{bundle_prefix}_pet_pack.zip",
                [(pet_pack_dir, pet_id)],
            )
        )
    _, _, total_b = sync_flat_files(files, target_id, drive_label)
    return sum(1 for p in files if p.exists()), total_b


def sync_stage23() -> None:
    cats_build = ROOT / "build" / "cats_v1"
    bundles_dir = cats_build / "bundles"
    stage2_dir = cats_build / "stage2"
    stage3_dir = cats_build / "stage3_british"
    pet_pack_dir = ROOT / "build" / "laypaw_win" / "assets" / "pets" / "british_blue"

    assets_root_id = ensure_folder(DRIVE_ROOT_NAME)
    cats_v1_id = ensure_folder("cats_v1", assets_root_id)
    stage2_id = ensure_folder("stage2", cats_v1_id)
    stage3_id = ensure_folder("stage3_british", cats_v1_id)

    total_bytes = 0
    total_files = 0

    if stage2_dir.is_dir():
        s2_bundle = pack_tree_bundle(bundles_dir / "cats_v1_stage2_complete.zip", [(stage2_dir, "stage2")])
        s2_files = [
            stage2_dir / "review" / "compare_british_blue.png",
            stage2_dir / "review" / "compare_ragdoll.png",
            stage2_dir / "review" / "compare_orange_tabby.png",
            s2_bundle,
        ]
        _, _, b2 = sync_flat_files(s2_files, stage2_id, "cats_v1/stage2")
        total_bytes += b2
        total_files += sum(1 for p in s2_files if p.exists())

    f3, b3 = _sync_clip_stage(
        stage_dir=stage3_dir,
        pet_pack_dir=pet_pack_dir,
        pet_id="british_blue",
        bundle_prefix="stage3_british",
        target_id=stage3_id,
        drive_label="cats_v1/stage3_british",
        bundles_dir=bundles_dir,
    )
    total_files += f3
    total_bytes += b3

    print(f"GDRIVE_STAGE23_OK  total_files={total_files} total_mb={total_bytes / (1024 * 1024):.2f}")


def sync_stage4() -> None:
    cats_build = ROOT / "build" / "cats_v1"
    bundles_dir = cats_build / "bundles"
    pets_root = ROOT / "build" / "laypaw_win" / "assets" / "pets"

    assets_root_id = ensure_folder(DRIVE_ROOT_NAME)
    cats_v1_id = ensure_folder("cats_v1", assets_root_id)
    stage4_id = ensure_folder("stage4", cats_v1_id)

    total_bytes = 0
    total_files = 0
    for pet_id, dir_name in (("ragdoll", "stage4_ragdoll"), ("orange_tabby", "stage4_orange_tabby")):
        sub_id = ensure_folder(pet_id, stage4_id)
        fn, bn = _sync_clip_stage(
            stage_dir=cats_build / dir_name,
            pet_pack_dir=pets_root / pet_id,
            pet_id=pet_id,
            bundle_prefix=dir_name,
            target_id=sub_id,
            drive_label=f"cats_v1/stage4/{pet_id}",
            bundles_dir=bundles_dir,
        )
        total_files += fn
        total_bytes += bn

    print(f"GDRIVE_STAGE4_OK  total_files={total_files} total_mb={total_bytes / (1024 * 1024):.2f}")


def sync_local_dir(local_dir: Path, drive_rel_path: str) -> None:
    if not local_dir.is_dir():
        raise NotADirectoryError(f"Not a directory: {local_dir}")
    parts = [p for p in drive_rel_path.replace("\\", "/").split("/") if p]
    target_root_id = ensure_path([DRIVE_ROOT_NAME, *parts])
    folder_cache: dict[tuple[str, ...], str] = {(): target_root_id}

    all_files = [p for p in sorted(local_dir.rglob("*")) if p.is_file()]
    by_parent: dict[tuple[str, ...], list[Path]] = {}
    for p in all_files:
        rel_parent = p.relative_to(local_dir).parent.parts
        by_parent.setdefault(rel_parent, []).append(p)

    total_bytes = 0
    for rel_parent, files in by_parent.items():
        if rel_parent not in folder_cache:
            folder_cache[rel_parent] = ensure_path(list(rel_parent), target_root_id)
        label = "/".join([DRIVE_ROOT_NAME, *parts, *rel_parent])
        _, _, b = sync_flat_files(files, folder_cache[rel_parent], label)
        total_bytes += b
    print(f"GDRIVE_DIR_OK  files={len(all_files)} total_mb={total_bytes / (1024 * 1024):.2f}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Sync LayPaw assets and models to Google Drive.")
    parser.add_argument("--stage1", action="store_true", help="Sync Stage 1 Round 1 & Round 2 assets.")
    parser.add_argument("--stage23", action="store_true", help="Sync Stage 2 and Stage 3 British core bundles.")
    parser.add_argument("--stage4", action="store_true", help="Sync Stage 4 Ragdoll and Orange Tabby bundles.")
    parser.add_argument(
        "--sync-dir",
        nargs=2,
        metavar=("LOCAL_DIR", "DRIVE_REL_PATH"),
        help="Recursively sync a local directory into LayPaw-Assets/<DRIVE_REL_PATH>.",
    )
    args = parser.parse_args()

    if not args.stage1 and not args.stage23 and not args.stage4 and not args.sync_dir:
        parser.print_help()
        return 2

    if args.stage1:
        sync_stage1()
    if args.stage23:
        sync_stage23()
    if args.stage4:
        sync_stage4()
    if args.sync_dir:
        sync_local_dir(Path(args.sync_dir[0]).resolve(), args.sync_dir[1])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
