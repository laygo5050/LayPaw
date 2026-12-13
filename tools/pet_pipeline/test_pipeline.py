"""Automated self-contained tests for photo-to-2.5D pipeline & error recovery."""

from __future__ import annotations

import json
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from tools.pet_pipeline.layer_builder import build_pet_pack


def _make_synthetic_pet(
    out_path: Path,
    tail_side: str = "none",
    closed_eyes: bool = False,
    white_bg: bool = False,
    coat_rgb: tuple[int, int, int] = (232, 166, 86),
) -> Path:
    bg = (255, 255, 255, 255) if white_bg else (0, 0, 0, 0)
    im = Image.new("RGBA", (512, 512), bg)
    draw = ImageDraw.Draw(im)

    if tail_side == "left":
        draw.arc([58, 250, 198, 435], start=115, end=270, fill=(210, 138, 64, 255), width=28)
    elif tail_side == "right":
        draw.arc([314, 250, 454, 435], start=270, end=65, fill=(75, 72, 70, 255), width=28)

    # Torso & white chest
    draw.ellipse([168, 232, 344, 466], fill=(*coat_rgb, 255))
    draw.ellipse([212, 265, 300, 430], fill=(248, 245, 240, 255))
    # Cream front paws near bottom center-left / center-right
    draw.ellipse([198, 428, 244, 474], fill=(250, 244, 235, 255))
    draw.ellipse([268, 428, 314, 474], fill=(250, 244, 235, 255))

    # Ears & Head
    draw.polygon([(176, 164), (190, 74), (236, 132)], fill=(*coat_rgb, 255))
    draw.polygon([(336, 164), (322, 74), (276, 132)], fill=(*coat_rgb, 255))
    draw.ellipse([162, 108, 350, 278], fill=(*coat_rgb, 255))
    draw.ellipse([218, 178, 294, 260], fill=(248, 245, 240, 255))

    # Eyes & Nose
    if not closed_eyes:
        for ex in (218, 294):
            draw.ellipse([ex - 16, 168, ex + 16, 200], fill=(32, 28, 24, 255))
            draw.ellipse([ex - 6, 173, ex + 2, 181], fill=(255, 255, 255, 255))
    else:
        for ex in (218, 294):
            draw.arc([ex - 16, 174, ex + 16, 198], start=190, end=350, fill=(40, 32, 26, 255), width=5)
    draw.polygon([(248, 208), (264, 208), (256, 219)], fill=(58, 44, 44, 255))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    im.save(out_path)
    return out_path


def _verify_pack(pack_dir: Path, expected_tail_side: str) -> dict:
    rig_path = pack_dir / "rig.json"
    assert rig_path.is_file(), f"Missing rig.json in {pack_dir}"
    rig = json.loads(rig_path.read_text(encoding="utf-8"))
    assert rig["tail_side"] == expected_tail_side, f"Expected tail_side={expected_tail_side}, got {rig['tail_side']}"
    assert 0.2 < rig["eye_l_x"] < rig["eye_r_x"] < 0.85
    assert 0.15 < rig["eye_l_y"] < 0.60 and 0.15 < rig["eye_r_y"] < 0.60
    assert 0.35 < rig["neck_y"] < 0.78

    for fname in ("idle.lpimg", "pet.lpimg", "letter.lpimg", "idle_sclera.lpimg", "eye_iris.lpimg", "masks.lpimg"):
        p = pack_dir / fname
        assert p.is_file(), f"Missing {fname} in {pack_dir}"
        raw = p.read_bytes()
        assert raw[:4] == b"LPI1"
        w, h = struct.unpack("<II", raw[4:12])
        assert w == 512 and h == 512
        assert len(raw) == 12 + 512 * 512 * 4

    idle_raw = (pack_dir / "idle.lpimg").read_bytes()[12:]
    arr = np.frombuffer(idle_raw, dtype=np.uint8).reshape((512, 512, 4))
    assert arr[0, 0, 3] == 0 and arr[511, 511, 3] == 0
    assert int(arr[256, 256, 3]) > 200
    return rig


def test_multi_pet_packs_and_single_image_synthesis() -> None:
    tmp = Path(tempfile.mkdtemp(prefix="laypaw-pipe-test-"))
    try:
        # 1. Left-tail pet (3 transparent sprites)
        j_idle = _make_synthetic_pet(tmp / "src/juzi_idle.png", tail_side="left", white_bg=False)
        j_pet = _make_synthetic_pet(tmp / "src/juzi_pet.png", tail_side="left", closed_eyes=True, white_bg=False)
        res_juzi = build_pet_pack(
            idle_path=j_idle,
            pet_path=j_pet,
            letter_path=j_idle,
            out_dir=tmp / "juzi",
            pet_id="juzi",
            display_name="Juzi",
        )
        assert res_juzi["ok"]
        _verify_pack(tmp / "juzi", "left")

        # 2. Right-tail bicolor pet (white background matting + 2 images)
        c_idle = _make_synthetic_pet(tmp / "src/calico_idle.png", tail_side="right", white_bg=True, coat_rgb=(196, 132, 82))
        c_pet = _make_synthetic_pet(tmp / "src/calico_pet.png", tail_side="right", closed_eyes=True, white_bg=True, coat_rgb=(196, 132, 82))
        res_calico = build_pet_pack(
            idle_path=c_idle,
            pet_path=c_pet,
            out_dir=tmp / "calico_cat",
            pet_id="calico_cat",
            display_name="Calico",
        )
        assert res_calico["ok"]
        _verify_pack(tmp / "calico_cat", "right")

        # 3. Single-image symmetrical pet -> must synthesize pet & letter, detect no tail, preserve cream paws!
        n_idle = _make_synthetic_pet(tmp / "src/corgi_idle.png", tail_side="none", white_bg=True, coat_rgb=(218, 148, 72))
        res_corgi = build_pet_pack(
            idle_path=n_idle,
            out_dir=tmp / "corgi_dog",
            pet_id="corgi_dog",
            display_name="Corgi",
        )
        assert res_corgi["ok"]
        rig_c = _verify_pack(tmp / "corgi_dog", "none")
        assert rig_c["source_mode"]["pet"] == "synthesized"
        assert rig_c["source_mode"]["letter"] == "synthesized"
        idle_c = np.frombuffer((tmp / "corgi_dog" / "idle.lpimg").read_bytes()[12:], dtype=np.uint8).reshape((512, 512, 4))
        assert int(idle_c[455, 220, 3]) > 200, "Front left cream paw must remain opaque"
        assert int(idle_c[455, 290, 3]) > 200, "Front right cream paw must remain opaque"
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("OK  multi-pet auto-rigging & single-image synthesis checks")


def test_corrupt_import_preserves_existing_pet() -> None:
    tmp = Path(tempfile.mkdtemp(prefix="laypaw-err-test-"))
    try:
        pets_root = tmp / "pets"
        j_idle = _make_synthetic_pet(tmp / "src/existing_idle.png", tail_side="left", white_bg=False)
        existing = build_pet_pack(
            idle_path=j_idle,
            out_dir=pets_root / "juzi",
            pet_id="juzi",
            display_name="Juzi",
        )
        assert existing["ok"]
        sentinel = (pets_root / "juzi" / "idle.lpimg").read_bytes()

        corrupt = tmp / "broken.png"
        corrupt.write_bytes(b"not a real png image at all")
        empty = tmp / "empty.png"
        empty.write_bytes(b"")
        txt = tmp / "notes.txt"
        txt.write_text("hello", encoding="utf-8")

        for bad_file, pet_id in [(corrupt, "juzi"), (empty, "empty_pet"), (txt, "txt_pet")]:
            proc = subprocess.run(
                [
                    sys.executable, "-B", "-X", "utf8",
                    str(ROOT / "tools" / "pet_pipeline" / "import_pet.py"),
                    "--image", str(bad_file),
                    "--pet-id", pet_id,
                    "--out-root", str(pets_root),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            assert proc.returncode != 0, f"Expected failure on {bad_file.name}"
            payload = json.loads(proc.stdout.strip())
            assert payload["ok"] is False

        assert (pets_root / "juzi" / "idle.lpimg").read_bytes() == sentinel
        assert not (pets_root / "empty_pet").exists()
        assert not (pets_root / "txt_pet").exists()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("OK  error recovery & existing-pet preservation checks")


def main() -> int:
    test_multi_pet_packs_and_single_image_synthesis()
    test_corrupt_import_preserves_existing_pet()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
